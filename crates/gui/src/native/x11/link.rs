//! The connection, and what is asked through it all the time: properties,
//! messages, and whether something went wrong.

use super::lib::{AnyEvent, CLIENT_MESSAGE, ClientMessage, ErrorEvent, Libraries, P, SUBSTRUCTURE_MASKS, Xid};
use std::ffi::{CStr, c_char, c_int, c_long, c_ulong};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU8, Ordering};

macro_rules! names {
    ($($field:ident $name:literal)*) => {
        /// The numbers of the names that are used.
        pub struct Names { $(pub $field: Xid,)* }
        impl Names {
            fn new(l: &Libraries, d: P) -> Self {
                const ALL: &[&CStr] = &[$($name),*];
                let names: Vec<*const c_char> = ALL.iter().map(|n| n.as_ptr()).collect();
                let mut got = vec![0; ALL.len()];
                // SAFETY: as many names as numbers, and they end in zero.
                unsafe { (l.x.atoms)(d, names.as_ptr(), names.len() as c_int, 0, got.as_mut_ptr()) };
                let mut got = got.into_iter();
                Self { $($field: got.next().unwrap_or_default(),)* }
            }
        }
    };
}

names! {
    // The kinds of things.
    atom c"ATOM"
    atoms_2 c"ATOM_PAIR"
    cardinal c"CARDINAL"
    integer c"INTEGER"
    null c"NULL"
    string c"STRING"
    utf8 c"UTF8_STRING"
    incremental c"INCR"

    // What a window says of itself.
    name c"WM_NAME"
    class c"WM_CLASS"
    machine c"WM_CLIENT_MACHINE"
    limits c"WM_NORMAL_HINTS"
    limits_kind c"WM_SIZE_HINTS"
    hints c"WM_HINTS"
    protocols c"WM_PROTOCOLS"
    close c"WM_DELETE_WINDOW"
    ping c"_NET_WM_PING"
    long_name c"_NET_WM_NAME"
    process c"_NET_WM_PID"
    icon c"_NET_WM_ICON"
    kind c"_NET_WM_WINDOW_TYPE"
    normal c"_NET_WM_WINDOW_TYPE_NORMAL"
    dock c"_NET_WM_WINDOW_TYPE_DOCK"
    strut c"_NET_WM_STRUT"
    strut_part c"_NET_WM_STRUT_PARTIAL"
    desktop c"_NET_WM_DESKTOP"
    opaque c"_NET_WM_OPAQUE_REGION"
    user_time c"_NET_WM_USER_TIME"
    frame c"_MOTIF_WM_HINTS"
    start c"_NET_STARTUP_ID"
    start_begins c"_NET_STARTUP_INFO_BEGIN"
    start_goes_on c"_NET_STARTUP_INFO"

    // How it is.
    state c"_NET_WM_STATE"
    across c"_NET_WM_STATE_MAXIMIZED_HORZ"
    down c"_NET_WM_STATE_MAXIMIZED_VERT"
    hidden c"_NET_WM_STATE_HIDDEN"
    full c"_NET_WM_STATE_FULLSCREEN"
    above c"_NET_WM_STATE_ABOVE"
    sticky c"_NET_WM_STATE_STICKY"
    not_in_the_bar c"_NET_WM_STATE_SKIP_TASKBAR"
    not_in_the_pager c"_NET_WM_STATE_SKIP_PAGER"

    // What is asked of whoever has the windows.
    supported c"_NET_SUPPORTED"
    room c"_NET_WORKAREA"
    front c"_NET_ACTIVE_WINDOW"
    drag c"_NET_WM_MOVERESIZE"
    menu c"_GTK_SHOW_WINDOW_MENU"
    resources c"RESOURCE_MANAGER"

    // From one program to another.
    clipboard c"CLIPBOARD"
    primary c"PRIMARY"
    manager c"CLIPBOARD_MANAGER"
    save c"SAVE_TARGETS"
    targets c"TARGETS"
    several c"MULTIPLE"
    timestamp c"TIMESTAMP"
    text c"TEXT"
    plain c"text/plain"
    plain_utf8 c"text/plain;charset=utf-8"
    here c"AXIOKYN_SELECTION"
    dragged c"AXIOKYN_DRAG"
    now c"AXIOKYN_TIME"
    files c"text/uri-list"
    dnd c"XdndAware"
    dnd_enter c"XdndEnter"
    dnd_at c"XdndPosition"
    dnd_status c"XdndStatus"
    dnd_leave c"XdndLeave"
    dnd_drop c"XdndDrop"
    dnd_done c"XdndFinished"
    dnd_kinds c"XdndTypeList"
    dnd_selection c"XdndSelection"
    dnd_copy c"XdndActionCopy"
    dnd_move c"XdndActionMove"
    dnd_link c"XdndActionLink"
    dnd_proxy c"XdndProxy"
}

/// What a property has: of the two, the one of its format.
pub struct Property {
    pub kind: Xid,
    pub bytes: Vec<u8>,
    pub words: Vec<c_ulong>,
}

pub enum Value<'a> {
    Bytes(&'a [u8]),
    Words(&'a [c_ulong]),
}

/// The last thing that went wrong.
static WRONG: AtomicU8 = AtomicU8::new(0);

/// A window of another program may be gone when something is said to it:
/// nothing to do about it. (The one of the library ends the program.)
unsafe extern "C" fn on_error(_: P, e: *const ErrorEvent) -> c_int {
    // SAFETY: the library gives one that is alive.
    WRONG.store(unsafe { (*e).code }.max(1), Ordering::Relaxed);
    0
}

pub struct Link {
    pub l: Libraries,
    pub d: P,
    pub screen: c_int,
    pub root: Xid,
    pub names: Names,
}

impl Link {
    pub fn new() -> Result<Self, String> {
        let l = Libraries::open()?;
        // SAFETY: before anything else of it; the drivers use it from their
        // own threads.
        let (d, screen, root) = unsafe {
            (l.x.threads)();
            let d = (l.x.open)(std::ptr::null());
            if d.is_null() {
                return Err("the X11 desktop does not answer".into());
            }
            (l.x.on_error)(on_error);
            let screen = (l.x.screen)(d);
            (d, screen, (l.x.root)(d, screen))
        };
        Ok(Self { names: Names::new(&l, d), l, d, screen, root })
    }

    /// The number of a name that is not one of the known ones.
    pub fn named(&self, name: &str) -> Option<Xid> {
        let name = std::ffi::CString::new(name).ok()?;
        let mut got = 0;
        // SAFETY: one name, that ends in zero, and one number.
        unsafe { (self.l.x.atoms)(self.d, &name.as_ptr(), 1, 0, &mut got) };
        (got != 0).then_some(got)
    }
    pub fn flush(&self) {
        // SAFETY: the connection is open until the end.
        unsafe { (self.l.x.flush)(self.d) };
    }
    /// Until everything that was asked is done.
    pub fn sync(&self) {
        // SAFETY: as above.
        unsafe { (self.l.x.sync)(self.d, 0) };
    }
    /// Whether nothing went wrong with it.
    pub fn goes_well(&self, f: impl FnOnce()) -> bool {
        self.sync();
        WRONG.store(0, Ordering::Relaxed);
        f();
        self.sync();
        WRONG.load(Ordering::Relaxed) == 0
    }

    pub fn set(&self, window: Xid, property: Xid, kind: Xid, value: Value) {
        let (format, at, count) = match value {
            Value::Bytes(b) => (8, b.as_ptr(), b.len()),
            // The library takes a word for each, also where it sends half.
            Value::Words(w) => (32, w.as_ptr().cast(), w.len()),
        };
        // SAFETY: as many as it says.
        unsafe { (self.l.x.set)(self.d, window, property, kind, format, 0, at, count as c_int) };
    }
    pub fn unset(&self, window: Xid, property: Xid) {
        // SAFETY: only numbers.
        unsafe { (self.l.x.unset)(self.d, window, property) };
    }
    /// `take`: it is not there any more.
    pub fn read(&self, window: Xid, property: Xid, take: bool) -> Option<Property> {
        const ALL: c_long = 0x1fff_ffff;
        let (mut kind, mut format, mut count, mut left, mut at) = (0, 0, 0, 0, null_mut());
        // SAFETY: it writes where it is told, and says how many there are; a
        // word for each one of 32 bits.
        unsafe {
            let bad = (self.l.x.get)(
                self.d,
                window,
                property,
                0,
                ALL,
                c_int::from(take),
                0,
                &mut kind,
                &mut format,
                &mut count,
                &mut left,
                &mut at,
            );
            if bad != 0 || at.is_null() {
                return None;
            }
            let count = count as usize;
            let mut p = Property { kind, bytes: Vec::new(), words: Vec::new() };
            match format {
                8 => p.bytes = std::slice::from_raw_parts(at, count).to_vec(),
                32 => p.words = std::slice::from_raw_parts(at.cast::<c_ulong>(), count).to_vec(),
                _ => {}
            }
            (self.l.x.free)(at.cast());
            (kind != 0).then_some(p)
        }
    }

    /// Words from one program to another.
    pub fn tell(&self, to: Xid, window: Xid, about: Xid, data: [c_long; 5]) {
        self.send(to, 0, window, about, 32, data);
    }
    /// The same, for whoever has all the windows.
    pub fn ask(&self, window: Xid, about: Xid, data: [c_long; 5]) {
        self.send(self.root, SUBSTRUCTURE_MASKS, window, about, 32, data);
    }
    fn send(&self, to: Xid, mask: c_long, window: Xid, about: Xid, format: c_int, data: [c_long; 5]) {
        let (d, kind) = (self.d, CLIENT_MESSAGE);
        let mut e = AnyEvent::from(ClientMessage { kind, serial: 0, sent: 1, display: d, window, about, format, data });
        // SAFETY: it is of that kind.
        unsafe { (self.l.x.send)(d, to, 0, mask, &mut e) };
    }

    /// The program with that name has started: whoever shows that it was
    /// starting stops.
    pub fn started(&self, window: Xid, token: &str) {
        let quoted: String =
            token.chars().flat_map(|c| ['\\', c].into_iter().skip(usize::from(c != '"' && c != '\\'))).collect();
        let mut text = format!("remove: ID=\"{quoted}\"").into_bytes();
        text.push(0);
        const PROPERTY_CHANGES: c_long = 1 << 22;
        for (i, some) in text.chunks(20).enumerate() {
            let mut bytes = [0u8; 40];
            bytes[..some.len()].copy_from_slice(some);
            let data = std::array::from_fn(|i| {
                let b = &bytes[i * 8..i * 8 + 8];
                c_long::from_ne_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
            });
            let about = if i == 0 { self.names.start_begins } else { self.names.start_goes_on };
            self.send(self.root, PROPERTY_CHANGES, window, about, 8, data);
        }
    }

    /// Whether whoever has the windows knows of it.
    pub fn supports(&self, what: Xid) -> bool {
        self.read(self.root, self.names.supported, false).is_some_and(|p| p.words.contains(&what))
    }
}
