//! The libraries of the system that talk to an X11 desktop, opened when they
//! are needed: the graphics drivers show things on the same connection. Their
//! types are the ones of Xlib.h, XInput2.h, Xrandr.h and XShm.h.
#![allow(dead_code)]

use axiokyn_base::functions;
use axiokyn_base::library::Library;
use std::ffi::{CStr, c_char, c_int, c_long, c_short, c_uint, c_ulong, c_ushort, c_void};

pub type P = *mut c_void;
/// A window, an atom, a cursor…: something the desktop has a number for.
pub type Xid = c_ulong;
pub type Time = c_ulong;

/// What happened, of any kind: as large as the largest.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct AnyEvent(pub [c_long; 24]);

macro_rules! kinds {
    ($($(#[$m:meta])* $name:ident { $($field:ident: $type:ty),* $(,)? })*) => {$(
        $(#[$m])*
        #[repr(C)]
        #[derive(Clone, Copy, Debug)]
        pub struct $name {
            pub kind: c_int,
            pub serial: c_ulong,
            pub sent: c_int,
            pub display: P,
            $(pub $field: $type,)*
        }
    )*};
}

kinds! {
    /// A key; a button has the same ones.
    KeyEvent {
        window: Xid, root: Xid, sub: Xid, time: Time, x: c_int, y: c_int, root_x: c_int, root_y: c_int,
        state: c_uint, code: c_uint, same: c_int,
    }
    MotionEvent {
        window: Xid, root: Xid, sub: Xid, time: Time, x: c_int, y: c_int, root_x: c_int, root_y: c_int,
        state: c_uint, hint: c_char, same: c_int,
    }
    CrossingEvent {
        window: Xid, root: Xid, sub: Xid, time: Time, x: c_int, y: c_int, root_x: c_int, root_y: c_int,
        mode: c_int, detail: c_int, same: c_int, focus: c_int, state: c_uint,
    }
    FocusEvent { window: Xid, mode: c_int, detail: c_int }
    ExposeEvent { window: Xid, x: c_int, y: c_int, width: c_int, height: c_int, count: c_int }
    ConfigureEvent {
        event: Xid, window: Xid, x: c_int, y: c_int, width: c_int, height: c_int, border: c_int, above: Xid,
        redirect: c_int,
    }
    PropertyEvent { window: Xid, atom: Xid, time: Time, state: c_int }
    SelectionClear { window: Xid, selection: Xid, time: Time }
    SelectionRequest { owner: Xid, asker: Xid, selection: Xid, target: Xid, property: Xid, time: Time }
    SelectionNotify { asker: Xid, selection: Xid, target: Xid, property: Xid, time: Time }
    ClientMessage { window: Xid, about: Xid, format: c_int, data: [c_long; 5] }
    /// Of an extension: what it says is taken apart.
    Cookie { extension: c_int, what: c_int, cookie: c_uint, data: P }
    MappingEvent { window: Xid, request: c_int, first: c_int, count: c_int }
}

pub const KEY_PRESS: c_int = 2;
pub const KEY_RELEASE: c_int = 3;
pub const BUTTON_PRESS: c_int = 4;
pub const BUTTON_RELEASE: c_int = 5;
pub const MOTION: c_int = 6;
pub const ENTER: c_int = 7;
pub const LEAVE: c_int = 8;
pub const FOCUS_IN: c_int = 9;
pub const FOCUS_OUT: c_int = 10;
pub const EXPOSE: c_int = 12;
pub const MAP: c_int = 19;
pub const CONFIGURE: c_int = 22;
pub const PROPERTY: c_int = 28;
pub const SELECTION_CLEAR: c_int = 29;
pub const SELECTION_REQUEST: c_int = 30;
pub const SELECTION_NOTIFY: c_int = 31;
pub const CLIENT_MESSAGE: c_int = 33;
pub const MAPPING: c_int = 34;
pub const GENERIC: c_int = 35;

pub const KEY_MASK: c_long = 3;
pub const POINTER_MASK: c_long = 0b111_1100;
pub const EXPOSURE_MASK: c_long = 1 << 15;
pub const STRUCTURE_MASK: c_long = 1 << 17;
pub const SUBSTRUCTURE_MASKS: c_long = 1 << 19 | 1 << 20;
pub const FOCUS_MASK: c_long = 1 << 21;
pub const PROPERTY_MASK: c_long = 1 << 22;

impl AnyEvent {
    pub fn new() -> Self {
        Self([0; 24])
    }
    pub fn kind(&self) -> c_int {
        self.0[0] as c_int
    }
    /// The window it is of, in all but the ones of extensions.
    pub fn window(&self) -> Xid {
        self.0[4] as Xid
    }
    /// As the type it has: whoever asks has looked at its kind.
    pub fn of<T: Copy>(&self) -> T {
        assert!(size_of::<T>() <= size_of::<Self>() && align_of::<T>() <= align_of::<Self>());
        // SAFETY: only for the types above, where any bits are a value.
        unsafe { self.0.as_ptr().cast::<T>().read() }
    }
    pub fn from<T: Copy>(t: T) -> Self {
        assert!(size_of::<T>() <= size_of::<Self>() && align_of::<T>() <= align_of::<Self>());
        let mut e = Self::new();
        // SAFETY: it fits.
        unsafe { e.0.as_mut_ptr().cast::<T>().write(t) };
        e
    }
}

#[repr(C)]
pub struct ErrorEvent {
    pub kind: c_int,
    pub display: P,
    pub resource: Xid,
    pub serial: c_ulong,
    pub code: u8,
    pub request: u8,
    pub minor: u8,
}

#[repr(C)]
pub struct VisualInfo {
    pub visual: P,
    pub id: c_ulong,
    pub screen: c_int,
    pub depth: c_int,
    pub class: c_int,
    pub masks: [c_ulong; 3],
    pub colors: c_int,
    pub bits: c_int,
}

#[repr(C)]
#[derive(Default)]
pub struct WindowAttributes {
    pub back_pixmap: Xid,
    pub back_pixel: c_ulong,
    pub border_pixmap: Xid,
    pub border_pixel: c_ulong,
    pub bit_gravity: c_int,
    pub window_gravity: c_int,
    pub backing: c_int,
    pub planes: c_ulong,
    pub backing_pixel: c_ulong,
    pub save_under: c_int,
    pub events: c_long,
    pub not_events: c_long,
    pub redirect: c_int,
    pub colormap: Xid,
    pub cursor: Xid,
}

#[repr(C)]
#[derive(Default)]
pub struct Color {
    pub pixel: c_ulong,
    pub rgb: [c_ushort; 3],
    pub flags: c_char,
    pub pad: c_char,
}

#[repr(C)]
pub struct Point {
    pub x: c_short,
    pub y: c_short,
}

// ------------------------------------------------------- texts from other keys
#[repr(C)]
pub struct Styles {
    pub count: c_ushort,
    pub all: *const c_ulong,
}
#[repr(C)]
pub struct Callback {
    pub data: P,
    pub call: unsafe extern "C" fn(P, P, P) -> c_int,
}
#[repr(C)]
pub struct ImText {
    pub length: c_ushort,
    pub feedback: *const c_ulong,
    pub wide: c_int,
    pub text: P,
}
#[repr(C)]
pub struct Draw {
    pub caret: c_int,
    pub first: c_int,
    pub length: c_int,
    pub text: *const ImText,
}
#[repr(C)]
pub struct Caret {
    pub position: c_int,
    pub direction: c_int,
    pub style: c_int,
}

// ------------------------------------------------- the mouse with its extension
#[repr(C)]
pub struct Mask {
    pub device: c_int,
    pub length: c_int,
    pub mask: *const u8,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Bits {
    pub length: c_int,
    pub mask: *const u8,
}
#[repr(C)]
pub struct DeviceEvent {
    pub kind: c_int,
    pub serial: c_ulong,
    pub sent: c_int,
    pub display: P,
    pub extension: c_int,
    pub what: c_int,
    pub time: Time,
    pub device: c_int,
    pub source: c_int,
    pub detail: c_int,
    pub root: Xid,
    pub window: Xid,
    pub child: Xid,
    pub root_at: [f64; 2],
    pub at: [f64; 2],
    pub flags: c_int,
    pub buttons: Bits,
    pub valuators: Bits,
    pub values: *const f64,
    /// Those that are held, latched, locked, and all of them.
    pub modifiers: [c_int; 4],
    pub group: [c_int; 4],
}
#[repr(C)]
pub struct CrossingEvent2 {
    pub kind: c_int,
    pub serial: c_ulong,
    pub sent: c_int,
    pub display: P,
    pub extension: c_int,
    pub what: c_int,
    pub time: Time,
    pub device: c_int,
    pub source: c_int,
    pub detail: c_int,
    pub root: Xid,
    pub window: Xid,
    pub child: Xid,
    pub root_at: [f64; 2],
    pub at: [f64; 2],
    pub mode: c_int,
    pub focus: c_int,
    pub same: c_int,
    pub buttons: Bits,
    pub modifiers: [c_int; 4],
    pub group: [c_int; 4],
}
#[repr(C)]
pub struct Device {
    pub id: c_int,
    pub name: *const c_char,
    pub used: c_int,
    pub attached: c_int,
    pub enabled: c_int,
    pub count: c_int,
    pub classes: *const *const Class,
}
/// What a device has: only the ones that scroll are read whole.
#[repr(C)]
pub struct Class {
    pub kind: c_int,
    pub source: c_int,
    pub number: c_int,
}
#[repr(C)]
pub struct ScrollClass {
    pub kind: c_int,
    pub source: c_int,
    pub number: c_int,
    pub way: c_int,
    pub increment: f64,
    pub flags: c_int,
}
#[repr(C)]
pub struct ValuatorClass {
    pub kind: c_int,
    pub source: c_int,
    pub number: c_int,
    pub label: Xid,
    pub least: f64,
    pub most: f64,
    pub value: f64,
    pub resolution: c_int,
    pub mode: c_int,
}
pub const VALUATOR: c_int = 2;
pub const SCROLL: c_int = 3;
pub mod xi {
    use std::ffi::c_int;
    pub const CHANGED: c_int = 1;
    pub const HIERARCHY: c_int = 11;
    pub const PRESS: c_int = 4;
    pub const RELEASE: c_int = 5;
    pub const MOTION: c_int = 6;
    pub const ENTER: c_int = 7;
    pub const LEAVE: c_int = 8;
    pub const TOUCH_BEGIN: c_int = 18;
    pub const TOUCH_UPDATE: c_int = 19;
    pub const TOUCH_END: c_int = 20;
    /// Made up from something else.
    pub const EMULATED: c_int = 1 << 16;
}

// ---------------------------------------------------------------- the screens
#[repr(C)]
pub struct Resources {
    pub time: Time,
    pub configured: Time,
    pub crtc_count: c_int,
    pub crtcs: *const Xid,
    pub output_count: c_int,
    pub outputs: *const Xid,
    pub mode_count: c_int,
    pub modes: *const Mode,
}
#[repr(C)]
pub struct Mode {
    pub id: Xid,
    pub size: [c_uint; 2],
    pub clock: c_ulong,
    pub across: [c_uint; 2],
    pub width_total: c_uint,
    pub skew: c_uint,
    pub down: [c_uint; 2],
    pub height_total: c_uint,
    pub name: *const c_char,
    pub name_length: c_uint,
    pub flags: c_ulong,
}
#[repr(C)]
pub struct Crtc {
    pub time: Time,
    pub at: [c_int; 2],
    pub size: [c_uint; 2],
    pub mode: Xid,
}

/// Memory the desktop reads too.
#[repr(C)]
pub struct Segment {
    pub id: c_ulong,
    pub system: c_int,
    pub at: *mut u8,
    pub read_only: c_int,
}

type OnError = unsafe extern "C" fn(P, *const ErrorEvent) -> c_int;

functions! {
    pub struct X {
        fn threads as "XInitThreads"() -> c_int;
        fn open as "XOpenDisplay"(*const c_char) -> P;
        fn on_error as "XSetErrorHandler"(OnError) -> P;
        fn file as "XConnectionNumber"(P) -> c_int;
        fn screen as "XDefaultScreen"(P) -> c_int;
        fn root as "XRootWindow"(P, c_int) -> Xid;
        fn free as "XFree"(P) -> c_int;
        fn sync as "XSync"(P, c_int) -> c_int;
        fn flush as "XFlush"(P) -> c_int;
        fn pending as "XPending"(P) -> c_int;
        fn next as "XNextEvent"(P, *mut AnyEvent) -> c_int;
        fn next_of as "XCheckTypedWindowEvent"(P, Xid, c_int, *mut AnyEvent) -> c_int;
        fn data as "XGetEventData"(P, *mut Cookie) -> c_int;
        fn end_data as "XFreeEventData"(P, *mut Cookie);
        fn filter as "XFilterEvent"(*mut AnyEvent, Xid) -> c_int;
        fn send as "XSendEvent"(P, Xid, c_int, c_long, *mut AnyEvent) -> c_int;
        fn atoms as "XInternAtoms"(P, *const *const c_char, c_int, c_int, *mut Xid) -> c_int;
        fn extension as "XQueryExtension"(P, *const c_char, *mut c_int, *mut c_int, *mut c_int) -> c_int;
        fn most as "XExtendedMaxRequestSize"(P) -> c_long;
        fn most_plain as "XMaxRequestSize"(P) -> c_long;

        fn visual as "XMatchVisualInfo"(P, c_int, c_int, c_int, *mut VisualInfo) -> c_int;
        fn raise as "XRaiseWindow"(P, Xid) -> c_int;
        fn focus as "XSetInputFocus"(P, Xid, c_int, Time) -> c_int;
        fn colormap as "XCreateColormap"(P, Xid, P, c_int) -> Xid;
        fn window as "XCreateWindow"(P, Xid, c_int, c_int, c_uint, c_uint, c_uint, c_int, c_uint, P, c_ulong, *const WindowAttributes) -> Xid;
        fn end_window as "XDestroyWindow"(P, Xid) -> c_int;
        fn map as "XMapWindow"(P, Xid) -> c_int;
        fn withdraw as "XWithdrawWindow"(P, Xid, c_int) -> c_int;
        fn iconify as "XIconifyWindow"(P, Xid, c_int) -> c_int;
        fn resize as "XResizeWindow"(P, Xid, c_uint, c_uint) -> c_int;
        fn place as "XMoveResizeWindow"(P, Xid, c_int, c_int, c_uint, c_uint) -> c_int;
        fn listen as "XSelectInput"(P, Xid, c_long) -> c_int;
        fn translate as "XTranslateCoordinates"(P, Xid, Xid, c_int, c_int, *mut c_int, *mut c_int, *mut Xid) -> c_int;
        fn set as "XChangeProperty"(P, Xid, Xid, Xid, c_int, c_int, *const u8, c_int) -> c_int;
        fn unset as "XDeleteProperty"(P, Xid, Xid) -> c_int;
        fn get as "XGetWindowProperty"(P, Xid, Xid, c_long, c_long, c_int, Xid, *mut Xid, *mut c_int, *mut c_ulong, *mut c_ulong, *mut *mut u8) -> c_int;

        fn own as "XSetSelectionOwner"(P, Xid, Xid, Time) -> c_int;
        fn owner as "XGetSelectionOwner"(P, Xid) -> Xid;
        fn convert as "XConvertSelection"(P, Xid, Xid, Xid, Xid, Time) -> c_int;

        fn pointer as "XQueryPointer"(P, Xid, *mut Xid, *mut Xid, *mut c_int, *mut c_int, *mut c_int, *mut c_int, *mut c_uint) -> c_int;
        fn ungrab as "XUngrabPointer"(P, Time) -> c_int;
        fn grab as "XGrabPointer"(P, Xid, c_int, c_uint, c_int, c_int, Xid, Xid, Time) -> c_int;
        fn grab_as as "XChangeActivePointerGrab"(P, c_uint, Xid, Time) -> c_int;
        fn grab_keys as "XGrabKeyboard"(P, Xid, c_int, c_int, c_int, Time) -> c_int;
        fn ungrab_keys as "XUngrabKeyboard"(P, Time) -> c_int;
        fn font_cursor as "XCreateFontCursor"(P, c_uint) -> Xid;
        fn pixmap_cursor as "XCreatePixmapCursor"(P, Xid, Xid, *const Color, *const Color, c_uint, c_uint) -> Xid;
        fn bitmap as "XCreateBitmapFromData"(P, Xid, *const u8, c_uint, c_uint) -> Xid;
        fn end_pixmap as "XFreePixmap"(P, Xid) -> c_int;
        fn cursor as "XDefineCursor"(P, Xid, Xid) -> c_int;

        fn repeat as "XkbSetDetectableAutoRepeat"(P, c_int, *mut c_int) -> c_int;
        fn mapping as "XRefreshKeyboardMapping"(*mut AnyEvent) -> c_int;
        fn key as "XLookupString"(*mut AnyEvent, *mut u8, c_int, *mut c_ulong, P) -> c_int;
        fn sym as "XkbKeycodeToKeysym"(P, u8, c_int, c_int) -> c_ulong;
        fn code as "XKeysymToKeycode"(P, c_ulong) -> u8;
        fn take_key as "XGrabKey"(P, c_int, c_uint, Xid, c_int, c_int, c_int) -> c_int;
        fn leave_key as "XUngrabKey"(P, c_int, c_uint, Xid) -> c_int;
        fn keys as "XQueryKeymap"(P, *mut u8) -> c_int;
        fn locale as "XSetLocaleModifiers"(*const c_char) -> *const c_char;
        fn im as "XOpenIM"(P, P, *const c_char, *const c_char) -> P;
        fn ic_focus as "XSetICFocus"(P);
        fn end_ic as "XDestroyIC"(P);
        fn text as "Xutf8LookupString"(P, *mut AnyEvent, *mut u8, c_int, *mut c_ulong, *mut c_int) -> c_int;

        fn gc as "XCreateGC"(P, Xid, c_ulong, P) -> P;
        fn end_gc as "XFreeGC"(P, P) -> c_int;
        fn image as "XCreateImage"(P, P, c_uint, c_int, c_int, *mut u8, c_uint, c_uint, c_int, c_int) -> P;
        fn put as "XPutImage"(P, Xid, P, P, c_int, c_int, c_int, c_int, c_uint, c_uint) -> c_int;
    }
}

/// The ones that take as many things as one gives them.
#[derive(Clone, Copy)]
pub struct Many {
    /// `XGetIMValues`, `XSetIMValues`, `XSetICValues`: nothing if it went
    /// well.
    pub im_values: unsafe extern "C" fn(P, ...) -> *const c_char,
    pub set_im: unsafe extern "C" fn(P, ...) -> *const c_char,
    pub set_ic: unsafe extern "C" fn(P, ...) -> *const c_char,
    /// `XCreateIC`.
    pub ic: unsafe extern "C" fn(P, ...) -> P,
    /// `XVaCreateNestedList`.
    pub list: unsafe extern "C" fn(c_int, ...) -> P,
}

functions! {
    /// Memory that is shared with the desktop (libXext).
    pub struct Shm {
        fn is as "XShmQueryExtension"(P) -> c_int;
        fn attach as "XShmAttach"(P, *mut Segment) -> c_int;
        fn detach as "XShmDetach"(P, *mut Segment) -> c_int;
        fn image as "XShmCreateImage"(P, P, c_uint, c_int, *mut u8, *mut Segment, c_uint, c_uint) -> P;
        fn put as "XShmPutImage"(P, Xid, P, P, c_int, c_int, c_int, c_int, c_uint, c_uint, c_int) -> c_int;
    }
}
functions! {
    /// The wheels that turn less than a notch, and the fingers (libXi).
    pub struct Input {
        fn version as "XIQueryVersion"(P, *mut c_int, *mut c_int) -> c_int;
        fn listen as "XISelectEvents"(P, Xid, *const Mask, c_int) -> c_int;
        fn devices as "XIQueryDevice"(P, c_int, *mut c_int) -> *const Device;
        fn end_devices as "XIFreeDeviceInfo"(*const Device);
    }
}
functions! {
    /// How often each screen is painted (libXrandr).
    pub struct Screens {
        fn is as "XRRQueryExtension"(P, *mut c_int, *mut c_int) -> c_int;
        fn listen as "XRRSelectInput"(P, Xid, c_int);
        fn resources as "XRRGetScreenResourcesCurrent"(P, Xid) -> *mut Resources;
        fn end_resources as "XRRFreeScreenResources"(*mut Resources);
        fn crtc as "XRRGetCrtcInfo"(P, *mut Resources, Xid) -> *mut Crtc;
        fn end_crtc as "XRRFreeCrtcInfo"(*mut Crtc);
    }
}
functions! {
    /// The shapes of the mouse of the theme (libXcursor).
    pub struct Cursors {
        fn load as "XcursorLibraryLoadCursor"(P, *const c_char) -> Xid;
    }
}

/// What there is of all that.
pub struct Libraries {
    pub x: X,
    pub many: Many,
    pub shm: Option<Shm>,
    pub input: Option<Input>,
    pub screens: Option<Screens>,
    pub cursors: Option<Cursors>,
}

impl Libraries {
    pub fn open() -> Result<Self, String> {
        let l = Library::open(&["libX11.so.6", "libX11.so"]).ok_or("there is no libX11")?;
        let lacks = |n: &str| format!("libX11 has no {n}");
        let find = |n: &CStr| l.find(n).ok_or_else(|| lacks(&n.to_string_lossy()));
        // SAFETY: the functions of those names have these types.
        let many = unsafe {
            Many {
                im_values: std::mem::transmute::<P, unsafe extern "C" fn(P, ...) -> *const c_char>(find(
                    c"XGetIMValues",
                )?),
                set_im: std::mem::transmute::<P, unsafe extern "C" fn(P, ...) -> *const c_char>(find(c"XSetIMValues")?),
                set_ic: std::mem::transmute::<P, unsafe extern "C" fn(P, ...) -> *const c_char>(find(c"XSetICValues")?),
                ic: std::mem::transmute::<P, unsafe extern "C" fn(P, ...) -> P>(find(c"XCreateIC")?),
                list: std::mem::transmute::<P, unsafe extern "C" fn(c_int, ...) -> P>(find(c"XVaCreateNestedList")?),
            }
        };
        let open = |names: [&str; 2]| Library::open(&names);
        Ok(Self {
            x: X::load(|n| l.find(n)).map_err(lacks)?,
            many,
            shm: open(["libXext.so.6", "libXext.so"]).and_then(|l| Shm::load(|n| l.find(n)).ok()),
            input: open(["libXi.so.6", "libXi.so"]).and_then(|l| Input::load(|n| l.find(n)).ok()),
            screens: open(["libXrandr.so.2", "libXrandr.so"]).and_then(|l| Screens::load(|n| l.find(n)).ok()),
            cursors: open(["libXcursor.so.1", "libXcursor.so"]).and_then(|l| Cursors::load(|n| l.find(n)).ok()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::offset_of;

    /// As the headers have them, measured with a C compiler.
    #[test]
    fn the_types_are_as_in_c() {
        let sizes = [
            (size_of::<AnyEvent>(), 192),
            (size_of::<KeyEvent>(), 96),
            (offset_of!(KeyEvent, code), 84),
            (offset_of!(MotionEvent, same), 88),
            (offset_of!(CrossingEvent, state), 96),
            (offset_of!(ExposeEvent, count), 56),
            (offset_of!(ConfigureEvent, above), 72),
            (offset_of!(PropertyEvent, state), 56),
            (offset_of!(SelectionRequest, time), 72),
            (offset_of!(SelectionNotify, time), 64),
            (offset_of!(ClientMessage, data), 56),
            (offset_of!(Cookie, data), 48),
            (offset_of!(ErrorEvent, code), 32),
            (offset_of!(VisualInfo, depth), 20),
            (size_of::<VisualInfo>(), 64),
            (size_of::<WindowAttributes>(), 112),
            (offset_of!(WindowAttributes, colormap), 96),
            (size_of::<Color>(), 16),
            (offset_of!(ImText, text), 24),
            (offset_of!(Draw, text), 16),
            (offset_of!(DeviceEvent, at), 104),
            (offset_of!(DeviceEvent, flags), 120),
            (offset_of!(DeviceEvent, valuators), 144),
            (offset_of!(DeviceEvent, values), 160),
            (offset_of!(DeviceEvent, modifiers), 168),
            (offset_of!(CrossingEvent2, mode), 120),
            (offset_of!(CrossingEvent2, buttons), 136),
            (offset_of!(CrossingEvent2, modifiers), 152),
            (offset_of!(Device, classes), 32),
            (offset_of!(ScrollClass, increment), 16),
            (offset_of!(ValuatorClass, value), 40),
            (offset_of!(Resources, modes), 56),
            (size_of::<Mode>(), 80),
            (offset_of!(Mode, height_total), 48),
            (offset_of!(Crtc, mode), 24),
            (offset_of!(Segment, at), 16),
        ];
        for (i, (here, there)) in sizes.into_iter().enumerate() {
            assert_eq!(here, there, "number {i}");
        }
    }
}
