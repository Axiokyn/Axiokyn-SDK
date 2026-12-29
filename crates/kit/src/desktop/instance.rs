// SPDX-License-Identifier: GPL-3.0-or-later
//! One instance only: the first one to start owns the app's name on D-Bus
//! (`org.freedesktop.Application`, what desktop files with
//! `DBusActivatable` use); a later one hands it what it was asked for and
//! ends. The desktop's activation token goes along, which is what lets the
//! open window come to the front on Wayland.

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

/// Asks to be the only one of the app `id` in this session, or hands `asked`
/// to the one that is.
pub fn claim_session(id: &str, asked: &Asked) -> Claim {
    #[cfg(target_os = "linux")]
    return claim(&crate::desktop::bus::Bus::Session, id, asked);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (id, asked);
        Claim::Alone
    }
}

#[cfg(target_os = "linux")]
pub use linux::{Instance, claim};

/// Not on this system yet.
#[cfg(not(target_os = "linux"))]
pub struct Instance;

#[cfg(not(target_os = "linux"))]
impl Instance {
    pub fn on_asked(&self, _f: impl Fn(Asked) + Send + 'static) {}
}

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use zbus::blocking::Connection;
    use zbus::fdo::{RequestNameFlags, RequestNameReply};
    use zbus::names::WellKnownName;
    use zbus::zvariant::{OwnedValue, Value};

    use super::{Asked, Claim, Request};
    use crate::desktop::bus::Bus;

    const INTERFACE: &str = "org.freedesktop.Application";

    type Handler = Box<dyn Fn(Asked) + Send>;

    /// What arrives before anybody listens waits.
    #[derive(Default)]
    struct Inbox {
        waiting: Vec<Asked>,
        handler: Option<Handler>,
    }

    /// The name, held while it lives.
    pub struct Instance {
        _conn: Connection,
        inbox: Arc<Mutex<Inbox>>,
    }

    impl Instance {
        /// Who gets the requests, on a D-Bus thread: what came before first.
        pub fn on_asked(&self, f: impl Fn(Asked) + Send + 'static) {
            let mut inbox = self.inbox.lock().unwrap_or_else(|e| e.into_inner());
            for asked in inbox.waiting.drain(..) {
                f(asked);
            }
            inbox.handler = Some(Box::new(f));
        }
    }

    struct Application(Arc<Mutex<Inbox>>);

    impl Application {
        fn ask(&self, request: Request, platform: &HashMap<String, OwnedValue>) {
            let token = ["activation-token", "desktop-startup-id"]
                .iter()
                .find_map(|k| platform.get(*k).and_then(|v| v.downcast_ref::<String>().ok()))
                .filter(|t| !t.is_empty());
            let asked = Asked { request, token };
            let mut inbox = self.0.lock().unwrap_or_else(|e| e.into_inner());
            match &inbox.handler {
                Some(f) => f(asked),
                // Nobody sends this many before the window is up.
                None if inbox.waiting.len() < 64 => inbox.waiting.push(asked),
                None => {}
            }
        }
    }

    #[zbus::interface(name = "org.freedesktop.Application")]
    impl Application {
        #[zbus(name = "Activate")]
        fn activate(&self, platform_data: HashMap<String, OwnedValue>) {
            self.ask(Request::Activate, &platform_data);
        }

        #[zbus(name = "Open")]
        fn open(&self, uris: Vec<String>, platform_data: HashMap<String, OwnedValue>) {
            let files: Vec<String> = uris
                .iter()
                .filter_map(|u| crate::desktop::url::to_local_file(u))
                .map(|p| p.to_string_lossy().into_owned())
                .collect();
            let request = if files.is_empty() { Request::Activate } else { Request::Open(files) };
            self.ask(request, &platform_data);
        }

        #[zbus(name = "ActivateAction")]
        fn activate_action(
            &self,
            action_name: String,
            _parameter: Vec<OwnedValue>,
            platform_data: HashMap<String, OwnedValue>,
        ) {
            self.ask(Request::Action(action_name), &platform_data);
        }
    }

    /// The object path the specification gives an app: its id with '.' as
    /// '/' and '-' as '_'.
    pub(super) fn object_path(id: &str) -> String {
        format!("/{}", id.replace('.', "/").replace('-', "_"))
    }

    /// Takes the name `id`, or hands `asked` to the one that has it.
    pub fn claim(bus: &Bus, id: &str, asked: &Asked) -> Claim {
        let inbox = Arc::new(Mutex::new(Inbox::default()));
        let attempt = || -> zbus::Result<Claim> {
            let conn = bus.connect(Duration::from_secs(5))?;
            let path = object_path(id);
            // The object first: whoever sees the name finds it there.
            conn.object_server().at(path.as_str(), Application(inbox.clone()))?;
            let dbus = zbus::blocking::fdo::DBusProxy::new(&conn)?;
            let name = WellKnownName::try_from(id)?;
            match dbus.request_name(name, RequestNameFlags::DoNotQueue.into())? {
                RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner => {
                    Ok(Claim::First(Instance { _conn: conn, inbox: inbox.clone() }))
                }
                _ => {
                    forward(&conn, id, &path, asked)?;
                    Ok(Claim::Forwarded)
                }
            }
        };
        attempt().unwrap_or_else(|e| {
            eprintln!("{}: one instance only: {e}", crate::app::app().binary);
            Claim::Alone
        })
    }

    fn forward(conn: &Connection, id: &str, path: &str, asked: &Asked) -> zbus::Result<()> {
        let mut platform: HashMap<&str, Value> = HashMap::new();
        if let Some(token) = &asked.token {
            platform.insert("activation-token", Value::from(token.as_str()));
            platform.insert("desktop-startup-id", Value::from(token.as_str()));
        }
        let call = |method: &str| match &asked.request {
            Request::Activate => conn.call_method(Some(id), path, Some(INTERFACE), method, &(platform.clone(),)),
            Request::Open(files) => {
                let uris: Vec<String> = files.iter().map(|f| crate::desktop::url::file_url(f.as_ref())).collect();
                conn.call_method(Some(id), path, Some(INTERFACE), method, &(uris, platform.clone()))
            }
            Request::Action(name) => {
                let nothing: Vec<Value> = Vec::new();
                conn.call_method(Some(id), path, Some(INTERFACE), method, &(name.as_str(), nothing, platform.clone()))
            }
        };
        call(match asked.request {
            Request::Activate => "Activate",
            Request::Open(_) => "Open",
            Request::Action(_) => "ActivateAction",
        })
        .map(|_| ())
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
        assert_eq!(ask(&[&here]), Request::Open(vec![here.clone()]));
        assert_eq!(ask(&[&crate::desktop::url::file_url(here.as_ref())]), Request::Open(vec![here.clone()]));
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn the_path_of_an_id() {
        assert_eq!(linux::object_path("com.axiokyn.My-App"), "/com/axiokyn/My_App");
    }
}
