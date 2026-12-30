//! D-Bus: talking to the other programs of the session, and being asked.
//!
//! A [`Bus`] is a connection, and a thread that reads what comes: answers,
//! signals and calls. What it is given to call runs on that thread, so it has
//! to be quick, and it cannot wait for an answer ([`Bus::ask`] is for that).

mod wire;

use crate::sys;
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak, mpsc};
use std::time::Duration;
pub use wire::{Handle, Kind, Message, Value, types};

/// Why something was not done, by the name it has on the bus.
#[derive(Clone, PartialEq, Debug)]
pub struct Error {
    pub name: String,
    pub text: String,
}

impl Error {
    fn new(name: &str, text: impl Into<String>) -> Self {
        Self { name: format!("org.freedesktop.DBus.Error.{name}"), text: text.into() }
    }
    /// There is no such thing to ask for.
    pub fn unknown(name: &str) -> Self {
        Self::new("UnknownMethod", name)
    }
    /// What it was asked with is not right.
    pub fn wrong(text: impl Into<String>) -> Self {
        Self::new("InvalidArgs", text)
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let name = self.name.strip_prefix("org.freedesktop.DBus.Error.").unwrap_or(&self.name);
        if self.text.is_empty() { f.write_str(name) } else { write!(f, "{} ({name})", self.text) }
    }
}
impl std::error::Error for Error {}
impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::new("Disconnected", e.to_string())
    }
}

pub type Answer = Result<Vec<Value>, Error>;

type Then = Box<dyn FnOnce(&Bus, Answer) + Send>;
type OnCall = Arc<dyn Fn(&Bus, &Message) -> Answer + Send + Sync>;
type OnSignal = Arc<dyn Fn(&Bus, &Message) + Send + Sync>;

/// The bus itself, which answers as one more program.
const ITSELF: &str = "org.freedesktop.DBus";
const ITS_PATH: &str = "/org/freedesktop/DBus";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
/// How long an answer is waited for, if nobody says.
const PATIENCE: Duration = Duration::from_secs(5);

/// A connection; the last one that goes closes it.
#[derive(Clone)]
pub struct Bus(Arc<Inner>);

struct Inner {
    out: Mutex<UnixStream>,
    serial: AtomicU32,
    /// Its name on the bus; none when there is only one program at the other end.
    name: OnceLock<String>,
    reader: OnceLock<std::thread::ThreadId>,
    /// None once it is closed.
    waiting: Mutex<Option<HashMap<u32, Then>>>,
    served: Mutex<Vec<(String, bool, OnCall)>>,
    heard: Mutex<Vec<(Signals, OnSignal)>>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        // The thread that reads ends too.
        let _ = lock(&self.out).shutdown(std::net::Shutdown::Both);
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Which signals: what is empty can be any.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Signals {
    /// Who sends them. A name that is not its own one (":1.42") is a wish: the
    /// bus brings the ones of who has it, and another can send one to here.
    /// What matters is listened to with [`Bus::owner`].
    pub from: String,
    pub path: String,
    pub interface: String,
    pub name: String,
    /// The text that comes first in them.
    pub first: String,
}

impl Signals {
    fn rule(&self) -> String {
        let parts = [
            ("sender", &self.from),
            ("path", &self.path),
            ("interface", &self.interface),
            ("member", &self.name),
            ("arg0", &self.first),
        ];
        let said = parts.iter().filter(|p| !p.1.is_empty()).map(|(k, v)| format!(",{k}='{v}'"));
        "type='signal'".to_owned() + &said.collect::<String>()
    }
    fn is(&self, m: &Message) -> bool {
        let same = |mine: &str, its: &str| mine.is_empty() || mine == its;
        same(&self.path, &m.path)
            && same(&self.interface, &m.interface)
            && same(&self.name, &m.member)
            && (self.first.is_empty() || m.text(0) == self.first)
            // A name anyone can take is not the one they come with.
            && (!self.from.starts_with(':') && self.from != ITSELF || m.sender == self.from)
    }
}

/// Where a program is and what is asked of it.
#[derive(Clone, Copy, Debug)]
pub struct To<'a> {
    pub name: &'a str,
    pub path: &'a str,
    pub interface: &'a str,
}

impl Bus {
    /// The one of the session.
    pub fn session() -> Result<Self, Error> {
        match std::env::var("DBUS_SESSION_BUS_ADDRESS") {
            Ok(a) if !a.is_empty() => Self::at(&a),
            _ => {
                let dir =
                    std::env::var("XDG_RUNTIME_DIR").map_err(|_| Error::new("NoServer", "there is no session bus"))?;
                Self::at(&format!("unix:path={dir}/bus"))
            }
        }
    }
    /// The one of the computer.
    pub fn system() -> Result<Self, Error> {
        let a = std::env::var("DBUS_SYSTEM_BUS_ADDRESS").unwrap_or_default();
        Self::at(if a.is_empty() { "unix:path=/run/dbus/system_bus_socket" } else { &a })
    }
    /// One at an address: `unix:path=/run/…`.
    pub fn at(address: &str) -> Result<Self, Error> {
        let mut last = Error::new("BadAddress", format!("no way to {address:?}"));
        for one in address.split(';') {
            match open(one) {
                None => {}
                Some(Err(e)) => last = e.into(),
                Some(Ok(stream)) => {
                    let bus = Self::over(greet(stream)?)?;
                    let name = bus.itself("Hello", vec![])?;
                    let _ = bus.0.name.set(name.first().and_then(Value::text).unwrap_or_default().to_owned());
                    return Ok(bus);
                }
            }
        }
        Err(last)
    }
    /// With only one program at the other end, which does the same: nobody has
    /// a name.
    pub fn over(stream: UnixStream) -> Result<Self, Error> {
        stream.set_read_timeout(None)?;
        stream.set_write_timeout(Some(PATIENCE))?;
        let input = stream.try_clone()?;
        let bus = Self(Arc::new(Inner {
            out: Mutex::new(stream),
            serial: AtomicU32::new(1),
            name: OnceLock::new(),
            reader: OnceLock::new(),
            waiting: Mutex::new(Some(HashMap::new())),
            served: Mutex::default(),
            heard: Mutex::default(),
        }));
        let weak = Arc::downgrade(&bus.0);
        let thread = std::thread::Builder::new().name("bus".into()).spawn(move || {
            // Until it is closed at one of its ends.
            let _ = read(io::BufReader::new(input), &weak);
            if let Some(inner) = weak.upgrade() {
                let left = lock(&inner.waiting).take();
                // Who waits for a signal has to know too.
                lock(&inner.heard).clear();
                let bus = Self(inner);
                for (_, then) in left.into_iter().flatten() {
                    then(&bus, Err(Error::new("Disconnected", "the bus is closed")));
                }
            }
        })?;
        let _ = bus.0.reader.set(thread.thread().id());
        Ok(bus)
    }

    /// Its own name, ":1.42", if it is on a bus.
    pub fn name(&self) -> Option<&str> {
        self.0.name.get().map(|n| &**n)
    }

    fn send(&self, m: &Message, serial: u32) -> Result<(), Error> {
        let (bytes, files) = m.write(serial).ok_or_else(|| Error::wrong("a message that cannot be written"))?;
        let mut out = lock(&self.0.out);
        let files: Vec<_> = files.iter().map(|f| f.0.as_raw_fd()).collect();
        // The files go with the first bytes.
        let sent = if files.is_empty() { Ok(0) } else { sys::send_files(&*out, &bytes, &files) };
        sent.and_then(|n| out.write_all(&bytes[n..])).map_err(|e| {
            // After half of a message there cannot be another.
            let _ = out.shutdown(std::net::Shutdown::Both);
            e.into()
        })
    }
    fn serial(&self) -> u32 {
        // Never 0.
        loop {
            let n = self.0.serial.fetch_add(1, Ordering::Relaxed);
            if n > 0 {
                return n;
            }
        }
    }

    /// Asks for something; `then` gets the answer, on the thread of the bus.
    pub fn ask(&self, to: To, method: &str, body: Vec<Value>, then: impl FnOnce(&Bus, Answer) + Send + 'static) {
        self.asked(to, method, body, Box::new(then));
    }
    fn asked(&self, to: To, method: &str, body: Vec<Value>, then: Then) -> u32 {
        let serial = self.serial();
        let m = Message::call(to.name, to.path, to.interface, method, body);
        match lock(&self.0.waiting).as_mut() {
            Some(w) => drop(w.insert(serial, then)),
            None => {
                then(self, Err(Error::new("Disconnected", "the bus is closed")));
                return serial;
            }
        }
        if let Err(e) = self.send(&m, serial)
            && let Some(then) = lock(&self.0.waiting).as_mut().and_then(|w| w.remove(&serial))
        {
            then(self, Err(e));
        }
        serial
    }

    /// Asks for something and waits for the answer.
    pub fn call(&self, to: To, method: &str, body: Vec<Value>) -> Answer {
        self.call_within(PATIENCE, to, method, body)
    }
    pub fn call_within(&self, time: Duration, to: To, method: &str, body: Vec<Value>) -> Answer {
        if self.0.reader.get() == Some(&std::thread::current().id()) {
            // It would wait for itself.
            return Err(Error::new("Failed", "asked from the thread that reads the answers"));
        }
        let (tx, rx) = mpsc::channel();
        let serial = self.asked(to, method, body, Box::new(move |_, a| drop(tx.send(a))));
        rx.recv_timeout(time).unwrap_or_else(|_| {
            lock(&self.0.waiting).as_mut().and_then(|w| w.remove(&serial));
            Err(Error::new("NoReply", format!("{} does not answer {method}", to.name)))
        })
    }
    fn itself(&self, method: &str, body: Vec<Value>) -> Answer {
        self.call(To { name: ITSELF, path: ITS_PATH, interface: ITSELF }, method, body)
    }

    /// What a program says one of its things is.
    pub fn property(&self, of: To, name: &str) -> Result<Value, Error> {
        self.property_within(PATIENCE, of, name)
    }
    pub fn property_within(&self, time: Duration, of: To, name: &str) -> Result<Value, Error> {
        let to = To { interface: PROPERTIES, ..of };
        let answer = self.call_within(time, to, "Get", vec![of.interface.into(), name.into()])?;
        answer.into_iter().next().map(Value::plain).ok_or_else(|| Error::wrong("an empty answer"))
    }

    /// Whether someone has a name.
    pub fn has(&self, name: &str) -> bool {
        let answer = self.name().map(|_| self.itself("NameHasOwner", vec![name.into()]));
        // Who is alone at the other end is the one it is.
        answer.is_none_or(|a| a.is_ok_and(|a| a.first().and_then(Value::bool) == Some(true)))
    }
    /// The own name of who has one: what its messages come with.
    pub fn owner(&self, name: &str) -> Option<String> {
        self.itself("GetNameOwner", vec![name.into()]).ok()?.first()?.text().map(str::to_owned)
    }
    /// Takes a name, if nobody has it.
    pub fn take(&self, name: &str) -> Result<bool, Error> {
        const DO_NOT_QUEUE: u32 = 4;
        let answer = self.itself("RequestName", vec![name.into(), DO_NOT_QUEUE.into()])?;
        // It is the first one, or it had it.
        Ok(matches!(answer.first().and_then(Value::int), Some(1 | 4)))
    }
    pub fn leave(&self, name: &str) {
        self.ask(To { name: ITSELF, path: ITS_PATH, interface: ITSELF }, "ReleaseName", vec![name.into()], |_, _| {});
    }

    /// Tells everyone who listens that something happened.
    pub fn signal(&self, path: &str, interface: &str, name: &str, body: Vec<Value>) -> Result<(), Error> {
        self.send(&Message::signal(path, interface, name, body), self.serial())
    }
    /// Calls `f`, on the thread of the bus, each time one of these comes.
    pub fn listen(&self, to: Signals, f: impl Fn(&Bus, &Message) + Send + Sync + 'static) -> Result<(), Error> {
        let rule = to.rule();
        lock(&self.0.heard).push((to, Arc::new(f)));
        if self.name().is_some() {
            self.itself("AddMatch", vec![rule.into()])?;
        }
        Ok(())
    }

    /// Answers what is asked of a path; with `inside`, also of the ones in it.
    pub fn serve(&self, path: &str, inside: bool, f: impl Fn(&Bus, &Message) -> Answer + Send + Sync + 'static) {
        lock(&self.0.served).push((path.to_owned(), inside, Arc::new(f)));
    }
    /// Answers what is asked of an interface at a path.
    pub fn serve_interface(&self, path: &str, interface: Interface) {
        self.serve_interfaces(path, [interface]);
    }
    /// The same with several.
    pub fn serve_interfaces<const N: usize>(&self, path: &str, all: [Interface; N]) {
        self.serve(path, false, move |_, m| {
            if m.interface == "org.freedesktop.DBus.Introspectable" && m.member == "Introspect" {
                return Ok(vec![told(&all).into()]);
            }
            let of = if m.interface == PROPERTIES { m.text(0) } else { &m.interface };
            // Without a name, or with one that is not here: the first one says so.
            let one = all.iter().find(|i| i.name == of).or(all.first());
            one.map_or_else(|| Err(Error::unknown(&m.member)), |i| i.answer(m))
        });
    }

    fn came(&self, m: Message) {
        match m.kind {
            Kind::Call => {
                let find = |(path, inside, _): &&(String, bool, OnCall)| {
                    *path == m.path || *inside && m.path.strip_prefix(&**path).is_some_and(|r| r.starts_with('/'))
                };
                let served = lock(&self.0.served).iter().rev().find(find).map(|s| s.2.clone());
                let answer = match served {
                    _ if m.interface == "org.freedesktop.DBus.Peer" => match &*m.member {
                        "Ping" => Ok(vec![]),
                        _ => Err(Error::unknown(&m.member)),
                    },
                    Some(f) => f(self, &m),
                    None => Err(Error::new("UnknownObject", format!("nothing at {}", m.path))),
                };
                if !m.no_answer {
                    let _ = self.send(&m.answer(answer), self.serial());
                }
            }
            Kind::Return | Kind::Error => {
                let then = lock(&self.0.waiting).as_mut().and_then(|w| w.remove(&m.answers));
                if let Some(then) = then {
                    let answer = if m.kind == Kind::Return {
                        Ok(m.body)
                    } else {
                        Err(Error { text: m.text(0).to_owned(), name: m.error })
                    };
                    then(self, answer);
                }
            }
            Kind::Signal => {
                let all: Vec<_> = lock(&self.0.heard).iter().filter(|h| h.0.is(&m)).map(|h| h.1.clone()).collect();
                all.iter().for_each(|f| f(self, &m));
            }
        }
    }
}

fn read(mut input: impl Read, bus: &Weak<Inner>) -> io::Result<()> {
    loop {
        let mut bytes = vec![0; 16];
        input.read_exact(&mut bytes)?;
        let long = wire::length(&bytes).ok_or(io::ErrorKind::InvalidData)?;
        if long > wire::MOST {
            // Anyone can send one: it goes by, and the next ones are heard.
            io::copy(&mut input.by_ref().take(long as u64 - 16), &mut io::sink())?;
            continue;
        }
        bytes.resize(long, 0);
        input.read_exact(&mut bytes[16..])?;
        let Some(inner) = bus.upgrade() else { return Ok(()) };
        // One of a kind that is not known, or that is wrong, is left out.
        if let Some(m) = Message::read(&bytes) {
            Bus(inner).came(m);
        }
    }
}

fn open(address: &str) -> Option<io::Result<UnixStream>> {
    use std::os::linux::net::SocketAddrExt;
    let rest = address.strip_prefix("unix:")?;
    let get = |name: &str| rest.split(',').find_map(|kv| kv.strip_prefix(name)?.strip_prefix('=')).map(unescaped);
    if let Some(path) = get("path") {
        return Some(UnixStream::connect(std::ffi::OsString::from(path)));
    }
    if let Some(name) = get("abstract") {
        let a = std::os::unix::net::SocketAddr::from_abstract_name(name.as_bytes());
        return Some(a.and_then(|a| UnixStream::connect_addr(&a)));
    }
    let dir = std::env::var_os("XDG_RUNTIME_DIR").filter(|_| get("runtime").as_deref() == Some("yes"))?;
    Some(UnixStream::connect(std::path::Path::new(&dir).join("bus")))
}

/// With its "%2f" as what they are.
fn unescaped(text: &str) -> String {
    let mut out = Vec::new();
    let mut b = text.as_bytes();
    while let Some((&first, rest)) = b.split_first() {
        b = rest;
        let hex = |b: &[u8]| u8::from_str_radix(std::str::from_utf8(b).ok()?, 16).ok();
        match rest.get(..2).filter(|_| first == b'%').and_then(hex) {
            Some(v) => {
                out.push(v);
                b = &rest[2..];
            }
            None => out.push(first),
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Says who it is, as the bus wants before the first message.
fn greet(mut s: UnixStream) -> Result<UnixStream, Error> {
    s.set_read_timeout(Some(PATIENCE))?;
    s.set_write_timeout(Some(PATIENCE))?;
    let user = std::fs::metadata("/proc/self").map(|m| m.uid().to_string()).unwrap_or_default();
    let user: String = user.bytes().map(|b| format!("{b:02x}")).collect();
    s.write_all(format!("\0AUTH EXTERNAL {user}\r\n").as_bytes())?;
    if !line(&mut s)?.starts_with("OK") {
        // In a container it may be another for the bus, which knows who it is.
        s.write_all(b"AUTH EXTERNAL\r\n")?;
        if line(&mut s)?.starts_with("DATA") {
            s.write_all(b"DATA\r\n")?;
        }
        if !line(&mut s)?.starts_with("OK") {
            return Err(Error::new("AuthFailed", "the bus does not let it in"));
        }
    }
    // (It may not want files. Nothing else needs them.)
    s.write_all(b"NEGOTIATE_UNIX_FD\r\nBEGIN\r\n")?;
    line(&mut s)?;
    Ok(s)
}

fn line(s: &mut UnixStream) -> io::Result<String> {
    let mut out = Vec::new();
    while !out.ends_with(b"\r\n") && out.len() < 4096 {
        let mut b = [0];
        s.read_exact(&mut b)?;
        out.push(b[0]);
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

type Method = Box<dyn Fn(&Message) -> Answer + Send + Sync>;
type Property = Box<dyn Fn() -> Value + Send + Sync>;
type Set = Box<dyn Fn(&Value) + Send + Sync>;

/// What can be asked of a path: its methods, with the types they are asked
/// with, and its properties. It also tells what it has to who asks.
#[derive(Default)]
pub struct Interface {
    name: &'static str,
    methods: Vec<(&'static str, &'static str, &'static str, Method)>,
    signals: Vec<(&'static str, &'static str)>,
    properties: Vec<(&'static str, Property, Option<Set>)>,
}

impl Interface {
    pub fn new(name: &'static str) -> Self {
        Self { name, ..Self::default() }
    }
    /// `takes` and `gives`: the types, as D-Bus writes them.
    pub fn method(
        mut self,
        name: &'static str,
        takes: &'static str,
        gives: &'static str,
        f: impl Fn(&Message) -> Answer + Send + Sync + 'static,
    ) -> Self {
        self.methods.push((name, takes, gives, Box::new(f)));
        self
    }
    /// One it sends, only to tell that it does.
    pub fn signal(mut self, name: &'static str, gives: &'static str) -> Self {
        self.signals.push((name, gives));
        self
    }
    pub fn property(mut self, name: &'static str, f: impl Fn() -> Value + Send + Sync + 'static) -> Self {
        self.properties.push((name, Box::new(f), None));
        self
    }
    /// One that others can change: `set` gets what they want, of the same type.
    pub fn settable(
        mut self,
        name: &'static str,
        f: impl Fn() -> Value + Send + Sync + 'static,
        set: impl Fn(&Value) + Send + Sync + 'static,
    ) -> Self {
        self.properties.push((name, Box::new(f), Some(Box::new(set))));
        self
    }

    fn answer(&self, m: &Message) -> Answer {
        let mine = |i: &str| i == self.name || i.is_empty();
        match (&*m.interface, &*m.member) {
            (PROPERTIES, "Get") if mine(m.text(0)) => {
                let p = self.properties.iter().find(|p| p.0 == m.text(1));
                let p = p.ok_or_else(|| Error::new("UnknownProperty", m.text(1)))?;
                Ok(vec![Value::Variant(Box::new(p.1()))])
            }
            (PROPERTIES, "GetAll") if mine(m.text(0)) => {
                Ok(vec![Value::map(self.properties.iter().map(|p| (p.0, p.1())))])
            }
            (PROPERTIES, "GetAll") => Ok(vec![Value::map([])]),
            (PROPERTIES, "Set") => {
                let p = self.properties.iter().find(|p| mine(m.text(0)) && p.0 == m.text(1));
                let p = p.ok_or_else(|| Error::new("UnknownProperty", m.text(1)))?;
                let set = p.2.as_ref().ok_or_else(|| Error::new("PropertyReadOnly", m.text(1)))?;
                let new = m.body.get(2).cloned().map(Value::plain).filter(|v| v.signature() == p.1().signature());
                set(&new.ok_or_else(|| Error::wrong(m.text(1)))?);
                Ok(vec![])
            }
            (i, name) if mine(i) => {
                let method = self.methods.iter().find(|x| x.0 == name);
                let (_, takes, _, f) = method.ok_or_else(|| Error::unknown(name))?;
                if m.signature != *takes {
                    return Err(Error::wrong(format!("{name} takes {takes:?}, not {:?}", m.signature)));
                }
                f(m)
            }
            (i, _) => Err(Error::new("UnknownInterface", i)),
        }
    }

    fn told(&self) -> String {
        let mut out = format!("<interface name=\"{}\">", self.name);
        let args = |types: &str, way: &str| -> String {
            wire::types(types).iter().map(|t| format!("<arg type=\"{t}\"{way}/>")).collect()
        };
        for (name, takes, gives, _) in &self.methods {
            let (takes, gives) = (args(takes, " direction=\"in\""), args(gives, " direction=\"out\""));
            out += &format!("<method name=\"{name}\">{takes}{gives}</method>");
        }
        for (name, gives) in &self.signals {
            out += &format!("<signal name=\"{name}\">{}</signal>", args(gives, ""));
        }
        for (name, f, set) in &self.properties {
            let access = if set.is_some() { "readwrite" } else { "read" };
            out += &format!("<property name=\"{name}\" type=\"{}\" access=\"{access}\"/>", f().signature());
        }
        out + "</interface>"
    }
}

fn told(all: &[Interface]) -> String {
    const HEAD: &str = "<!DOCTYPE node PUBLIC \"-//freedesktop//DTD D-BUS Object Introspection 1.0//EN\" \"http://www.freedesktop.org/standards/dbus/1.0/introspect.dtd\">\n<node>";
    let all: String = all.iter().map(Interface::told).collect();
    format!("{HEAD}{all}</node>")
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: To = To { name: "", path: "/a", interface: "x.Y" };

    fn both() -> (Bus, Bus) {
        let (a, b) = UnixStream::pair().unwrap();
        (Bus::over(a).unwrap(), Bus::over(b).unwrap())
    }

    #[test]
    fn asked_and_answered() {
        let (a, b) = both();
        let twice = |m: &Message| Ok(vec![(m.int(0) as i32 * 2).into()]);
        b.serve_interface(
            "/a",
            Interface::new("x.Y")
                .method("Twice", "i", "i", twice)
                .property("Size", || 7u32.into())
                .signal("Changed", "s"),
        );
        assert_eq!(a.call(AT, "Twice", vec![21.into()]), Ok(vec![42.into()]));
        assert_eq!(a.property(AT, "Size"), Ok(7u32.into()));
        let error = |method, body| a.call(AT, method, body).unwrap_err().name;
        assert!(error("Twice", vec!["a".into()]).ends_with("InvalidArgs"));
        assert!(error("Thrice", vec![]).ends_with("UnknownMethod"));
        assert!(a.call(To { path: "/b", ..AT }, "Twice", vec![]).unwrap_err().name.ends_with("UnknownObject"));
        let told = a.call(To { interface: "org.freedesktop.DBus.Introspectable", ..AT }, "Introspect", vec![]).unwrap();
        let told = told[0].text().unwrap().to_owned();
        for part in ["<arg type=\"i\" direction=\"in\"/>", "name=\"Size\" type=\"u\"", "<signal name=\"Changed\">"] {
            assert!(told.contains(part), "{part} in {told}");
        }
    }

    #[test]
    fn two_at_a_path() {
        let (a, b) = both();
        let size = Arc::new(Mutex::new(1.0));
        let (now, new) = (size.clone(), size.clone());
        let one = Interface::new("x.One").property("Name", || "one".into());
        let set = move |v: &Value| *lock(&new) = v.float().unwrap();
        let two = Interface::new("x.Two").settable("Size", move || (*lock(&now)).into(), set);
        b.serve_interfaces("/a", [one, two]);
        let at = |interface| To { interface, ..AT };
        assert_eq!(a.property(at("x.One"), "Name"), Ok("one".into()));
        assert_eq!(a.property(at("x.Two"), "Size"), Ok(1.0.into()));
        let set = |interface: &str, name: &str, v: Value| {
            a.call(at(PROPERTIES), "Set", vec![interface.into(), name.into(), Value::any(v)]).map_err(|e| e.name)
        };
        assert_eq!(set("x.Two", "Size", 2.5.into()), Ok(vec![]));
        assert_eq!(*lock(&size), 2.5);
        assert!(set("x.Two", "Size", "large".into()).unwrap_err().ends_with("InvalidArgs"));
        assert!(set("x.One", "Name", "two".into()).unwrap_err().ends_with("PropertyReadOnly"));
        assert!(set("x.Two", "Name", "two".into()).unwrap_err().ends_with("UnknownProperty"));
        let told = a.call(at("org.freedesktop.DBus.Introspectable"), "Introspect", vec![]).unwrap();
        let told = told[0].text().unwrap().to_owned();
        assert!(told.contains("x.One") && told.contains("name=\"Size\" type=\"d\" access=\"readwrite\""), "{told}");
    }

    #[test]
    fn signals_and_what_asks_from_the_thread() {
        let (a, b) = both();
        let (tx, rx) = mpsc::channel();
        let only = Signals { path: "/a".into(), first: "me".into(), ..Signals::default() };
        b.serve("/in", true, |_, m| Ok(vec![m.path.clone().into()]));
        a.listen(only, move |bus, m| {
            let tx = tx.clone();
            assert!(bus.call(AT, "No", vec![]).is_err(), "it would never end");
            let what = m.int(1);
            let to = To { path: "/in/side", ..AT };
            bus.ask(to, "Any", vec![], move |_, answer| tx.send((what, answer)).unwrap());
        })
        .unwrap();
        b.signal("/a", "x.Y", "Changed", vec!["you".into(), 1.into()]).unwrap();
        b.signal("/b", "x.Y", "Changed", vec!["me".into(), 2.into()]).unwrap();
        b.signal("/a", "x.Y", "Changed", vec!["me".into(), 3.into()]).unwrap();
        assert_eq!(rx.recv_timeout(PATIENCE), Ok((3, Ok(vec!["/in/side".into()]))));
        assert!(rx.recv_timeout(Duration::from_millis(50)).is_err());
    }

    #[test]
    fn who_goes_is_noticed() {
        let (a, b) = both();
        b.serve("/a", false, |_, _| std::process::abort());
        // Nobody answers this one: the other end goes.
        let (tx, rx) = mpsc::channel();
        drop(b);
        a.ask(AT, "Any", vec![], move |_, answer| tx.send(answer.is_err()).unwrap());
        assert_eq!(rx.recv_timeout(PATIENCE), Ok(true));
        assert!(a.call(AT, "Any", vec![]).is_err());
    }

    #[test]
    fn one_too_long_goes_by() {
        let (mut a, b) = UnixStream::pair().unwrap();
        let b = Bus::over(b).unwrap();
        let (tx, rx) = mpsc::channel();
        b.listen(Signals::default(), move |_, m| tx.send(m.int(0)).unwrap()).unwrap();
        let one = |n: i32| Message::signal("/a", "x.Y", "C", vec![n.into()]).write(1).unwrap().0;
        let mut long = one(1);
        let body = wire::MOST as u32;
        long[4..8].copy_from_slice(&body.to_le_bytes());
        long.resize(long.len() - 4 + body as usize, 0);
        for m in [one(2), long, one(3)] {
            a.write_all(&m).unwrap();
        }
        assert_eq!([rx.recv_timeout(PATIENCE), rx.recv_timeout(PATIENCE)], [Ok(2), Ok(3)]);
    }

    #[test]
    fn a_file_goes_with_it() {
        let (a, mut b) = UnixStream::pair().unwrap();
        let a = Bus::over(a).unwrap();
        let (mut read, write) = io::pipe().unwrap();
        let body = vec!["a".into(), Value::file(write), Value::file(io::pipe().unwrap().1)];
        a.signal("/a", "x.Y", "C", body).unwrap();
        // Ours is closed, and there is still one: on its way.
        let end = std::thread::spawn(move || read.read(&mut [0]).unwrap());
        std::thread::sleep(Duration::from_millis(30));
        assert!(!end.is_finished());
        let mut bytes = vec![0; 16];
        b.read_exact(&mut bytes).unwrap();
        bytes.resize(wire::length(&bytes).unwrap(), 0);
        b.read_exact(&mut bytes[16..]).unwrap();
        // Who does not take it lets go of it.
        assert_eq!(end.join().unwrap(), 0);
        let m = Message::read(&bytes).unwrap();
        assert_eq!((&*m.signature, &m.body[1..]), ("shh", &[0u32.into(), 1u32.into()][..]));
    }

    #[test]
    fn addresses() {
        assert_eq!(unescaped("/run/a%20b%2fc%"), "/run/a b/c%");
        assert!(Bus::at("tcp:host=a").is_err() && Bus::at("unix:path=/no/such").is_err());
        let s = Signals { from: ITSELF.into(), name: "A".into(), ..Signals::default() };
        assert_eq!(s.rule(), "type='signal',sender='org.freedesktop.DBus',member='A'");
    }
}
