// SPDX-License-Identifier: GPL-3.0-or-later
//! One instance only: the first one to start owns the app's name on D-Bus
//! (`org.freedesktop.Application`, what desktop files with
//! `DBusActivatable` use); a later one hands it what it was asked for and
//! ends. The desktop's activation token goes along, which is what lets the
//! open window come to the front on Wayland. On Windows the name is that of
//! a pipe (windows/pipe.rs).

use std::sync::{Arc, Mutex};

/// What an instance is asked for.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// To come to the front.
    Activate,
    /// Files, as absolute paths.
    Open(Vec<String>),
    /// A quick action, by the name the desktop file gives it.
    Action(String),
}

/// A request and the activation token that came with it.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    pub request: Request,
    pub token: Option<String>,
}

/// What a command line asks for: files, or `--action=name`.
pub fn from_args(args: impl Iterator<Item = String>) -> Request {
    let mut files = Vec::new();
    for arg in args {
        if let Some(name) = arg.strip_prefix("--action=") {
            return Request::Action(name.to_owned());
        }
        if arg.starts_with("--") {
            continue;
        }
        let path = super::url::to_local_file(&arg).unwrap_or_else(|| arg.into());
        if path.exists() {
            files.push(super::url::absolute(&path).to_string_lossy().into_owned());
        }
    }
    if files.is_empty() { Request::Activate } else { Request::Open(files) }
}

/// The activation token this process was started with, taken out of the
/// environment so that no child gets it.
pub fn own_token() -> Option<String> {
    let mut token = None;
    for name in ["XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"] {
        if let Ok(value) = std::env::var(name) {
            token = token.or(Some(value).filter(|v| !v.is_empty()));
        }
    }
    token
}

/// What came of asking to be the only one.
pub enum Claim {
    /// This is the one: later ones will come to it.
    First(Instance),
    /// There was one; it has the request, and this process should end.
    Forwarded,
    /// No D-Bus, or an instance that does not answer: this one runs too.
    Alone,
}

type Handler = Box<dyn Fn(Asked) + Send>;

/// What arrives before anybody listens waits.
#[derive(Default)]
struct Inbox {
    waiting: Vec<Asked>,
    handler: Option<Handler>,
}

fn came(inbox: &Mutex<Inbox>, asked: Asked) {
    let mut inbox = inbox.lock().unwrap_or_else(|e| e.into_inner());
    match &inbox.handler {
        Some(f) => f(asked),
        // Nobody sends this many before the window is up.
        None if inbox.waiting.len() < 64 => inbox.waiting.push(asked),
        None => {}
    }
}

/// The name, held while it lives.
pub struct Instance {
    #[cfg(target_os = "linux")]
    _held: super::bus::Bus,
    #[cfg(windows)]
    _held: super::windows::pipe::Server,
    inbox: Arc<Mutex<Inbox>>,
}

impl Instance {
    /// Who gets the requests, on a thread of its own: what came before
    /// first.
    pub fn on_asked(&self, f: impl Fn(Asked) + Send + 'static) {
        let mut inbox = self.inbox.lock().unwrap_or_else(|e| e.into_inner());
        for asked in inbox.waiting.drain(..) {
            f(asked);
        }
        inbox.handler = Some(Box::new(f));
    }
}

fn alone(e: impl std::fmt::Display) -> Claim {
    eprintln!("{}: one instance only: {e}", crate::app::app().binary);
    Claim::Alone
}

/// Asks to be the only one of the app `id` in this session, or hands `asked`
/// to the one that is.
#[cfg(target_os = "linux")]
pub fn claim_session(id: &str, asked: &Asked) -> Claim {
    claim(super::bus::Bus::session(), id, asked)
}

/// The same on Windows.
#[cfg(windows)]
pub fn claim_session(id: &str, asked: &Asked) -> Claim {
    use super::windows::pipe;
    let inbox = Arc::new(Mutex::new(Inbox::default()));
    // Twice: the one that had it may be ending.
    for last in [false, true] {
        let its = inbox.clone();
        if let Some(server) = pipe::Server::new(id, move |asked| came(&its, asked)) {
            return Claim::First(Instance { _held: server, inbox });
        }
        match pipe::forward(id, &asked.request) {
            Ok(()) => return Claim::Forwarded,
            Err(e) if last => return alone(e),
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(100)),
        }
    }
    unreachable!()
}

#[cfg(target_os = "linux")]
pub use linux::claim;

#[cfg(target_os = "linux")]
mod linux {
    use std::sync::{Arc, Mutex};

    use super::{Asked, Claim, Inbox, Instance, Request, alone};
    use crate::desktop::bus::{Answer, Bus, Error, Interface, To, Value};
    use crate::desktop::url::{file_url, to_local_file};

    const INTERFACE: &str = "org.freedesktop.Application";

    fn came(inbox: &Mutex<Inbox>, request: Request, platform: Option<&Value>) -> Answer {
        let token = ["activation-token", "desktop-startup-id"]
            .iter()
            .find_map(|k| platform?.get(k)?.text())
            .filter(|t| !t.is_empty())
            .map(str::to_owned);
        super::came(inbox, Asked { request, token });
        Ok(vec![])
    }

    fn application(inbox: &Arc<Mutex<Inbox>>) -> Interface {
        let (activate, open, action) = (inbox.clone(), inbox.clone(), inbox.clone());
        Interface::new(INTERFACE)
            .method("Activate", "a{sv}", "", move |m| came(&activate, Request::Activate, m.body.first()))
            .method("Open", "asa{sv}", "", move |m| {
                let files: Vec<String> = m.body[0]
                    .all()
                    .iter()
                    .filter_map(|u| to_local_file(u.text()?))
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect();
                let request = if files.is_empty() { Request::Activate } else { Request::Open(files) };
                came(&open, request, m.body.get(1))
            })
            .method("ActivateAction", "sava{sv}", "", move |m| {
                came(&action, Request::Action(m.text(0).to_owned()), m.body.get(2))
            })
    }

    /// The object path the specification gives an app: its id with '.' as
    /// '/' and '-' as '_'.
    pub(super) fn object_path(id: &str) -> String {
        format!("/{}", id.replace('.', "/").replace('-', "_"))
    }

    /// Takes the name `id`, or hands `asked` to the one that has it.
    pub fn claim(bus: Result<Bus, Error>, id: &str, asked: &Asked) -> Claim {
        let attempt = || {
            let bus = bus?;
            let path = object_path(id);
            let inbox = Arc::new(Mutex::new(Inbox::default()));
            // The object first: whoever sees the name finds it there.
            bus.serve_interface(&path, application(&inbox));
            if bus.take(id)? {
                return Ok(Claim::First(Instance { _held: bus, inbox }));
            }
            forward(&bus, id, &path, asked)?;
            Ok(Claim::Forwarded)
        };
        attempt().unwrap_or_else(|e: Error| alone(e))
    }

    fn forward(bus: &Bus, id: &str, path: &str, asked: &Asked) -> Result<(), Error> {
        let token = asked.token.iter().flat_map(|t| ["activation-token", "desktop-startup-id"].map(|k| (k, t)));
        let platform = Value::map(token.map(|(k, t)| (k, t.as_str().into())));
        let (method, body) = match &asked.request {
            Request::Activate => ("Activate", vec![platform]),
            Request::Open(files) => ("Open", vec![Value::texts(files.iter().map(|f| file_url(f.as_ref()))), platform]),
            Request::Action(name) => {
                ("ActivateAction", vec![name.as_str().into(), Value::List("v".into(), vec![]), platform])
            }
        };
        bus.call(To { name: id, path, interface: INTERFACE }, method, body).map(|_| ())
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::os::unix::net::UnixStream;
        use std::sync::mpsc;

        #[test]
        fn a_later_one_hands_over_what_it_wants() {
            let (a, b) = UnixStream::pair().unwrap();
            let (first, later) = (Bus::over(a).unwrap(), Bus::over(b).unwrap());
            let inbox = Arc::new(Mutex::new(Inbox::default()));
            first.serve_interface("/com/x/A_b", application(&inbox));
            let send = |request: Request, token: Option<&str>| {
                let asked = Asked { request, token: token.map(str::to_owned) };
                forward(&later, "com.x.A-b", &object_path("com.x.A-b"), &asked).unwrap();
                asked
            };
            // Before anybody listens, and after.
            let mut sent = vec![send(Request::Open(vec!["/a b/ñ.txt".into(), "/c".into()]), Some("tok"))];
            let instance = Instance { _held: first, inbox };
            let (tx, rx) = mpsc::channel();
            instance.on_asked(move |asked| tx.send(asked).unwrap());
            sent.push(send(Request::Activate, None));
            sent.push(send(Request::Action("new".into()), Some("t2")));
            assert_eq!(rx.try_iter().collect::<Vec<_>>(), sent);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_line() {
        let ask = |args: &[&str]| from_args(args.iter().map(|a| (*a).to_owned()));
        assert_eq!(ask(&[]), Request::Activate);
        assert_eq!(ask(&["--whatever", "/no/such/file"]), Request::Activate);
        assert_eq!(ask(&["--action=new"]), Request::Action("new".into()));
        let here = std::env::current_exe().unwrap().to_string_lossy().into_owned();
        // (On Windows they come with the slashes of the stored paths.)
        for given in [here.clone(), crate::desktop::url::file_url(here.as_ref())] {
            let Request::Open(files) = ask(&[&given]) else { panic!("not opened") };
            assert_eq!(files.iter().map(std::path::Path::new).collect::<Vec<_>>(), [std::path::Path::new(&here)]);
        }
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn the_path_of_an_id() {
        assert_eq!(linux::object_path("com.axiokyn.My-App"), "/com/axiokyn/My_App");
    }
}
