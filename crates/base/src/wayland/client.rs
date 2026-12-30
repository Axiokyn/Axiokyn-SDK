//! The library of the system that talks to a Wayland desktop, opened when it
//! is needed: the graphics drivers show things on its connection, so there is
//! no way without it. What is said through it is in `protocol`.

use crate::functions;
use crate::library::Library;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::os::fd::{FromRawFd, OwnedFd};
use std::ptr::{NonNull, null, null_mut};
use std::rc::Rc;
use std::sync::OnceLock;

type P = *mut c_void;

#[repr(C)]
pub struct Message {
    pub name: *const c_char,
    pub signature: *const c_char,
    pub types: *const *const Interface,
}
#[repr(C)]
pub struct Interface {
    pub name: *const c_char,
    pub version: c_int,
    pub method_count: c_int,
    pub methods: *const Message,
    pub event_count: c_int,
    pub events: *const Message,
}
// They are only read, and nobody ever changes them.
unsafe impl Sync for Message {}
unsafe impl Sync for Interface {}

/// The types of what is only a number or a text.
pub struct Nothing(pub [*const Interface; 8]);
unsafe impl Sync for Nothing {}
pub static NONE: Nothing = Nothing([null(); 8]);

#[repr(C)]
#[derive(Clone, Copy)]
pub union Argument {
    number: i32,
    positive: u32,
    text: *const c_char,
    object: P,
    array: *const Array,
}
#[repr(C)]
struct Array {
    size: usize,
    room: usize,
    data: *const u8,
}

pub fn number(v: i32) -> Argument {
    Argument { number: v }
}
pub fn positive(v: u32) -> Argument {
    Argument { positive: v }
}
pub fn fixed(v: f64) -> Argument {
    number((v * 256.0).round() as i32)
}
/// It has to live until it was said.
pub fn text(v: &CStr) -> Argument {
    Argument { text: v.as_ptr() }
}
pub fn object(v: impl Into<Object>) -> Argument {
    Argument { object: v.into().0.as_ptr() }
}
/// Nothing: no object, no text, or one that is made with this.
pub fn no() -> Argument {
    Argument { object: null_mut() }
}
pub fn c_text(v: &str) -> CString {
    CString::new(v.replace('\0', "")).unwrap_or_default()
}

type Dispatcher = unsafe extern "C" fn(*const c_void, P, u32, *const Message, *const Argument) -> c_int;

functions! {
    struct Client {
        fn connect as "wl_display_connect"(*const c_char) -> P;
        fn disconnect as "wl_display_disconnect"(P);
        fn file as "wl_display_get_fd"(P) -> c_int;
        fn pending as "wl_display_dispatch_pending"(P) -> c_int;
        fn prepare as "wl_display_prepare_read"(P) -> c_int;
        fn read as "wl_display_read_events"(P) -> c_int;
        fn cancel as "wl_display_cancel_read"(P);
        fn flush as "wl_display_flush"(P) -> c_int;
        fn roundtrip as "wl_display_roundtrip"(P) -> c_int;
        fn error as "wl_display_get_error"(P) -> c_int;
        fn protocol_error as "wl_display_get_protocol_error"(P, *mut *const Interface, *mut u32) -> u32;
        fn say as "wl_proxy_marshal_array"(P, u32, *mut Argument);
        fn make as "wl_proxy_marshal_array_constructor_versioned"(P, u32, *mut Argument, *const Interface, u32) -> P;
        fn listen as "wl_proxy_add_dispatcher"(P, Dispatcher, *const c_void, P) -> c_int;
        fn listener as "wl_proxy_get_user_data"(P) -> P;
        fn end as "wl_proxy_destroy"(P);
        fn version as "wl_proxy_get_version"(P) -> u32;
    }
}

fn client() -> Result<&'static Client, String> {
    static CLIENT: OnceLock<Result<Client, String>> = OnceLock::new();
    let load = || {
        let l = Library::open(&["libwayland-client.so.0", "libwayland-client.so"]).ok_or("there is no libwayland")?;
        Client::load(|n| l.find(n)).map_err(|n| format!("libwayland has no {n}"))
    };
    CLIENT.get_or_init(load).as_ref().map_err(Clone::clone)
}
/// Only once there is a connection.
fn open() -> &'static Client {
    client().expect("the library of a connection")
}

/// Something the desktop and the program both know. It is only a name: what
/// was ended must not be used again.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Object(pub NonNull<c_void>);

/// One of the kinds of objects there are.
pub trait Said: From<Object> + Into<Object> + Copy {
    const INTERFACE: &'static Interface;
    /// The last version of it this program knows how to use.
    const LAST: u32;
}

type Heard = Rc<dyn Fn(u32, &Arguments)>;

impl Object {
    pub fn say(self, what: u32, with: &mut [Argument]) {
        // SAFETY: it is alive, and the arguments are the ones of the protocol
        // (`protocol` is made from it).
        unsafe { (open().say)(self.0.as_ptr(), what, with.as_mut_ptr()) }
    }

    pub fn make(self, what: u32, with: &mut [Argument], of: &'static Interface, version: u32) -> Object {
        // SAFETY: as in `say`.
        let p = unsafe { (open().make)(self.0.as_ptr(), what, with.as_mut_ptr(), of, version) };
        // The library only gives nothing when there is no memory left.
        Object(NonNull::new(p).expect("room for one more object"))
    }

    pub fn version(self) -> u32 {
        // SAFETY: it is alive.
        unsafe { (open().version)(self.0.as_ptr()) }
    }

    pub fn listen(self, f: impl Fn(u32, &Arguments) + 'static) {
        let f: Heard = Rc::new(f);
        let f = Box::into_raw(Box::new(f));
        // SAFETY: it is alive, and `f` lives until `end`.
        let done = unsafe { (open().listen)(self.0.as_ptr(), dispatch, f.cast(), f.cast()) };
        if done != 0 {
            // SAFETY: nobody took it.
            drop(unsafe { Box::from_raw(f) });
        }
    }

    /// Forgets it here, with who listens to it.
    pub fn end(self) {
        let c = open();
        // SAFETY: it is alive until here, and what `listen` left is a box of
        // that type. (While it is being called `dispatch` has another hold.)
        unsafe {
            let f = (c.listener)(self.0.as_ptr());
            (c.end)(self.0.as_ptr());
            if !f.is_null() {
                drop(Box::from_raw(f.cast::<Heard>()));
            }
        }
    }
}

/// What the library calls with everything that is heard.
unsafe extern "C" fn dispatch(
    f: *const c_void,
    _: P,
    what: u32,
    message: *const Message,
    with: *const Argument,
) -> c_int {
    // SAFETY: `f` is what `listen` left, alive because the object is.
    let f = unsafe { (*f.cast::<Heard>()).clone() };
    // SAFETY: the signature is a text of the program.
    let count = unsafe { CStr::from_ptr((*message).signature) };
    let count = count.to_bytes().iter().filter(|c| c.is_ascii_alphabetic()).count();
    // A panic must not go through the library.
    let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(what, &Arguments { with, count })));
    if done.is_err() {
        eprintln!("something the desktop said was not understood");
    }
    0
}

/// What comes with something the desktop says.
pub struct Arguments {
    with: *const Argument,
    count: usize,
}

impl Arguments {
    fn at(&self, i: usize) -> Argument {
        assert!(i < self.count);
        // SAFETY: there are `count` of them.
        unsafe { *self.with.add(i) }
    }
    pub fn number(&self, i: usize) -> i32 {
        // SAFETY: any bits are a number.
        unsafe { self.at(i).number }
    }
    pub fn positive(&self, i: usize) -> u32 {
        // SAFETY: any bits are a number.
        unsafe { self.at(i).positive }
    }
    pub fn fixed(&self, i: usize) -> f64 {
        self.number(i) as f64 / 256.0
    }
    pub fn text(&self, i: usize) -> String {
        // SAFETY: the protocol says it is a text, or nothing.
        let p = unsafe { self.at(i).text };
        if p.is_null() {
            return String::new();
        }
        // SAFETY: the library checked that it ends in zero.
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }
    pub fn object(&self, i: usize) -> Option<Object> {
        // SAFETY: the protocol says it is an object, or nothing.
        NonNull::new(unsafe { self.at(i).object }).map(Object)
    }
    pub fn array(&self, i: usize) -> Vec<u8> {
        // SAFETY: the protocol says it is an array.
        let Some(a) = (unsafe { self.at(i).array.as_ref() }) else { return Vec::new() };
        if a.data.is_null() {
            return Vec::new();
        }
        // SAFETY: it has that many bytes.
        unsafe { std::slice::from_raw_parts(a.data, a.size) }.to_vec()
    }
    /// It is of who hears it.
    pub fn file(&self, i: usize) -> OwnedFd {
        // SAFETY: the protocol says it is a file, and nobody else closes it.
        unsafe { OwnedFd::from_raw_fd(self.number(i)) }
    }
}

/// The connection.
pub struct Display(P);

impl Display {
    pub fn connect() -> Result<Self, String> {
        // SAFETY: nothing: the desktop of the environment.
        let p = unsafe { (client()?.connect)(null()) };
        if p.is_null() { Err("there is no Wayland desktop".into()) } else { Ok(Self(p)) }
    }

    pub fn pointer(&self) -> P {
        self.0
    }
    pub fn object(&self) -> Object {
        Object(NonNull::new(self.0).expect("a connection"))
    }
    pub fn file(&self) -> c_int {
        // SAFETY: the connection is open.
        unsafe { (open().file)(self.0) }
    }

    /// Tells who listens what has arrived.
    pub fn dispatch(&self) -> Result<(), String> {
        // SAFETY: the connection is open.
        self.check(unsafe { (open().pending)(self.0) })
    }

    /// From here on what arrives has to be read with [`read`](Self::read), or
    /// not with [`leave`](Self::leave). False if there is something to tell.
    pub fn prepare(&self) -> bool {
        // SAFETY: the connection is open.
        unsafe { (open().prepare)(self.0) == 0 }
    }
    pub fn read(&self) -> Result<(), String> {
        // SAFETY: after `prepare`.
        self.check(unsafe { (open().read)(self.0) })
    }
    pub fn leave(&self) {
        // SAFETY: after `prepare`.
        unsafe { (open().cancel)(self.0) }
    }

    /// Sends what was said. False if the desktop does not take more for now.
    pub fn flush(&self) -> Result<bool, String> {
        // SAFETY: the connection is open.
        if unsafe { (open().flush)(self.0) } >= 0 {
            return Ok(true);
        }
        let e = std::io::Error::last_os_error();
        match e.kind() {
            std::io::ErrorKind::WouldBlock => Ok(false),
            // Why it was closed is still to be read.
            std::io::ErrorKind::BrokenPipe => Ok(true),
            _ => Err(self.error(&e)),
        }
    }

    /// Waits until the desktop says something, and tells it to who listens.
    /// For who has nothing else to wait for.
    pub fn wait(&self) -> Result<(), String> {
        while !self.prepare() {
            self.dispatch()?;
        }
        let sent = self.flush().inspect_err(|_| self.leave())?;
        // (If it has more to send, also until the desktop takes it.)
        let mut got = false;
        while !got {
            let some = crate::sys::wait(&[(self.file(), !sent)], None);
            got = some.map_err(|e| e.to_string()).inspect_err(|_| self.leave())?[0];
        }
        self.read()?;
        self.dispatch()
    }

    /// Waits until the desktop has done all it was told.
    pub fn roundtrip(&self) -> Result<(), String> {
        // SAFETY: the connection is open.
        self.check(unsafe { (open().roundtrip)(self.0) })
    }

    fn check(&self, done: c_int) -> Result<(), String> {
        if done >= 0 { Ok(()) } else { Err(self.error(&std::io::Error::last_os_error())) }
    }

    fn error(&self, e: &std::io::Error) -> String {
        let (c, mut of, mut id) = (open(), null(), 0);
        // SAFETY: the connection is open, and it writes both.
        unsafe {
            if (c.error)(self.0) == 71 {
                // EPROTO: something said was wrong.
                let code = (c.protocol_error)(self.0, &mut of, &mut id);
                let name = of.as_ref().map_or("?".into(), |i: &Interface| CStr::from_ptr(i.name).to_string_lossy());
                return format!("the desktop closed the connection: error {code} of {name} {id}");
            }
        }
        format!("the desktop closed the connection: {e}")
    }
}

impl Drop for Display {
    fn drop(&mut self) {
        // SAFETY: nobody uses it any more.
        unsafe { (open().disconnect)(self.0) }
    }
}

/// A kind of object: its type, who hears it.
macro_rules! says {
    ($name:ident, $interface:ident, $last:literal $(, $event:ident)?) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub struct $name(pub Object);
        impl From<Object> for $name {
            fn from(o: Object) -> Self {
                Self(o)
            }
        }
        impl From<$name> for Object {
            fn from(o: $name) -> Self {
                o.0
            }
        }
        impl super::client::Said for $name {
            const INTERFACE: &'static Interface = &$interface;
            const LAST: u32 = $last;
        }
        $(impl $name {
            /// Who hears what the desktop says of it, until it ends.
            pub fn listen(self, f: impl Fn($event) + 'static) {
                self.0.listen(move |n, a| {
                    if let Some(e) = $event::read(n, a) {
                        f(e);
                    }
                });
            }
        })?
    };
}
pub(super) use says;
