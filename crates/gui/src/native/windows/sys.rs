//! What is asked of the system for the windows, as Microsoft wrote it.

pub use axiokyn_base::win::P;
pub use axiokyn_base::win::window::{
    CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow, DispatchMessageW, Long, Message, Point, PostMessageW,
    TranslateMessage, Word, class, icon,
};
use std::mem::{size_of, zeroed};
use std::ptr::null_mut;

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}
impl Rect {
    pub fn size(&self) -> [i32; 2] {
        [self.right - self.left, self.bottom - self.top]
    }
}

/// The first field of what a window is made with.
#[repr(C)]
pub struct Create {
    pub data: P,
}
#[repr(C)]
pub struct MinMax {
    pub reserved: Point,
    pub max_size: Point,
    pub max_place: Point,
    pub least: Point,
    pub most: Point,
}
#[repr(C)]
pub struct Monitor {
    pub size: u32,
    pub all: Rect,
    /// Without the bars.
    pub work: Rect,
    pub flags: u32,
    pub name: [u16; 32],
}
/// DEVMODEW: only its size and how often it is painted matter here.
#[repr(C, align(4))]
pub struct Mode(pub [u8; 220]);
#[repr(C)]
pub struct Track {
    pub size: u32,
    pub flags: u32,
    pub window: P,
    pub time: u32,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Touch {
    /// In hundredths of a pixel of the screen.
    pub x: i32,
    pub y: i32,
    pub source: P,
    pub id: u32,
    pub flags: u32,
    pub mask: u32,
    pub time: u32,
    pub extra: usize,
    pub wide: [u32; 2],
}
#[repr(C)]
pub struct Blur {
    pub flags: u32,
    pub on: i32,
    pub region: P,
    pub on_maximized: i32,
}
#[repr(C)]
pub struct Composition {
    pub style: u32,
    pub at: Point,
    pub area: Rect,
}
#[repr(C)]
pub struct Candidates {
    pub index: u32,
    pub style: u32,
    pub at: Point,
    pub area: Rect,
}
/// An INPUT with a key in it.
#[repr(C)]
pub struct KeyInput {
    pub kind: u64,
    pub key: u16,
    pub scan: u16,
    pub flags: u32,
    pub time: u32,
    pub extra: usize,
    pub rest: [u32; 2],
}
/// APPBARDATA.
#[repr(C)]
pub struct Bar {
    pub size: u32,
    pub window: P,
    pub message: u32,
    pub edge: u32,
    pub place: Rect,
    pub long: Long,
}

#[link(name = "user32", kind = "raw-dylib")]
unsafe extern "system" {
    pub fn SetProcessDpiAwarenessContext(how: isize) -> i32;
    pub fn PeekMessageW(m: *mut Message, w: P, from: u32, to: u32, take: u32) -> i32;
    pub fn SendMessageW(w: P, what: u32, word: Word, long: Long) -> Long;
    pub fn MsgWaitForMultipleObjectsEx(count: u32, all: *const P, ms: u32, what: u32, how: u32) -> u32;
    pub fn GetMessageExtraInfo() -> Long;
    pub fn GetMessageTime() -> i32;
    pub fn GetMessagePos() -> u32;
    pub fn SetTimer(w: P, id: usize, ms: u32, call: P) -> usize;
    pub fn KillTimer(w: P, id: usize) -> i32;
    pub fn GetWindowLongPtrW(w: P, which: i32) -> isize;
    pub fn SetWindowLongPtrW(w: P, which: i32, to: isize) -> isize;
    pub fn SetWindowPos(w: P, after: P, x: i32, y: i32, width: i32, height: i32, flags: u32) -> i32;
    pub fn SetWindowTextW(w: P, title: *const u16) -> i32;
    pub fn ShowWindow(w: P, how: i32) -> i32;
    pub fn IsZoomed(w: P) -> i32;
    pub fn IsIconic(w: P) -> i32;
    pub fn IsWindowVisible(w: P) -> i32;
    pub fn GetClientRect(w: P, r: *mut Rect) -> i32;
    pub fn GetWindowRect(w: P, r: *mut Rect) -> i32;
    pub fn ClientToScreen(w: P, p: *mut Point) -> i32;
    pub fn ValidateRect(w: P, r: *const Rect) -> i32;
    pub fn AdjustWindowRectExForDpi(r: *mut Rect, style: u32, menu: i32, more: u32, dpi: u32) -> i32;
    pub fn GetDpiForWindow(w: P) -> u32;
    pub fn MonitorFromWindow(w: P, or: u32) -> P;
    pub fn MonitorFromPoint(at: Point, or: u32) -> P;
    pub fn GetCursorPos(at: *mut Point) -> i32;
    pub fn GetMonitorInfoW(m: P, to: *mut Monitor) -> i32;
    pub fn EnumDisplaySettingsW(name: *const u16, which: u32, to: *mut Mode) -> i32;
    pub fn GetForegroundWindow() -> P;
    pub fn SetForegroundWindow(w: P) -> i32;
    pub fn GetLastActivePopup(w: P) -> P;
    pub fn GetActiveWindow() -> P;
    pub fn SendInput(count: u32, all: *const KeyInput, size: i32) -> u32;
    pub fn SetCapture(w: P) -> P;
    pub fn ReleaseCapture() -> i32;
    pub fn TrackMouseEvent(t: *mut Track) -> i32;
    pub fn SetCursor(c: P) -> P;
    pub fn LoadCursorW(program: P, name: *const u16) -> P;
    pub fn GetKeyState(key: i32) -> i16;
    pub fn GetKeyboardLayout(thread: u32) -> P;
    pub fn ToUnicodeEx(key: u32, scan: u32, held: *const u8, out: *mut u16, long: i32, flags: u32, layout: P) -> i32;
    pub fn RegisterTouchWindow(w: P, flags: u32) -> i32;
    pub fn GetTouchInputInfo(all: Long, count: u32, to: *mut Touch, size: i32) -> i32;
    pub fn CloseTouchInputHandle(all: Long) -> i32;
    pub fn OpenClipboard(w: P) -> i32;
    pub fn CloseClipboard() -> i32;
    pub fn EmptyClipboard() -> i32;
    pub fn GetClipboardData(kind: u32) -> P;
    pub fn SetClipboardData(kind: u32, what: P) -> P;
    pub fn GetDC(w: P) -> P;
    pub fn ReleaseDC(w: P, dc: P) -> i32;
}
#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    pub fn CreateWaitableTimerExW(who: P, name: *const u16, flags: u32, access: u32) -> P;
    pub fn SetWaitableTimer(t: P, when: *const i64, again: i32, call: P, data: P, resume: i32) -> i32;
}
#[link(name = "gdi32", kind = "raw-dylib")]
unsafe extern "system" {
    pub fn CreateRectRgn(x0: i32, y0: i32, x1: i32, y1: i32) -> P;
    pub fn DeleteObject(o: P) -> i32;
}
#[link(name = "dwmapi", kind = "raw-dylib")]
unsafe extern "system" {
    pub fn DwmEnableBlurBehindWindow(w: P, how: *const Blur) -> i32;
    pub fn DwmSetWindowAttribute(w: P, which: u32, to: *const u32, size: u32) -> i32;
}
#[link(name = "imm32", kind = "raw-dylib")]
unsafe extern "system" {
    pub fn ImmGetContext(w: P) -> P;
    pub fn ImmReleaseContext(w: P, c: P) -> i32;
    pub fn ImmGetCompositionStringW(c: P, what: u32, to: P, size: u32) -> i32;
    pub fn ImmSetCompositionWindow(c: P, f: *const Composition) -> i32;
    pub fn ImmSetCandidateWindow(c: P, f: *const Candidates) -> i32;
    pub fn ImmAssociateContextEx(w: P, c: P, flags: u32) -> i32;
}
#[link(name = "ole32", kind = "raw-dylib")]
unsafe extern "system" {
    pub fn RegisterDragDrop(w: P, target: P) -> i32;
    pub fn RevokeDragDrop(w: P) -> i32;
    pub fn ReleaseStgMedium(m: *mut super::files::Medium);
}
#[link(name = "shell32", kind = "raw-dylib")]
unsafe extern "system" {
    pub fn SHAppBarMessage(what: u32, bar: *mut Bar) -> usize;
}

pub fn low(v: isize) -> i32 {
    v as i16 as i32
}
pub fn high(v: isize) -> i32 {
    (v >> 16) as i16 as i32
}

/// The screen a window is on, or the nearest one.
pub fn monitor(w: P) -> Option<(P, Monitor)> {
    const NEAREST: u32 = 2;
    // SAFETY: numbers only, and it writes one as large as it says.
    unsafe {
        let it = MonitorFromWindow(w, NEAREST);
        let mut m = Monitor { size: size_of::<Monitor>() as u32, ..zeroed() };
        (GetMonitorInfoW(it, &mut m) != 0).then_some((it, m))
    }
}

/// How many times a second it is painted.
pub fn frequency(m: &Monitor) -> Option<u32> {
    const NOW: u32 = u32::MAX;
    const SIZE: usize = 68;
    const FREQUENCY: usize = 184;
    let mut mode = Mode([0; 220]);
    mode.0[SIZE..SIZE + 2].copy_from_slice(&220u16.to_le_bytes());
    // SAFETY: the name ends in zero, and it writes one as large as it says.
    if unsafe { EnumDisplaySettingsW(m.name.as_ptr(), NOW, &mut mode) } == 0 {
        return None;
    }
    let f = &mode.0[FREQUENCY..FREQUENCY + 4];
    // 0 and 1 are «as it comes».
    Some(u32::from_le_bytes([f[0], f[1], f[2], f[3]])).filter(|f| *f > 1)
}

/// The edges of a screen with a bar of the desktop that hides.
pub fn hidden_bars(m: &Monitor) -> [bool; 4] {
    const ONE_THAT_HIDES: u32 = 11;
    std::array::from_fn(|edge| {
        let size = size_of::<Bar>() as u32;
        // SAFETY: it only reads it.
        unsafe {
            let mut b = Bar { size, edge: edge as u32, place: m.all, ..zeroed() };
            SHAppBarMessage(ONE_THAT_HIDES, &mut b) != 0
        }
    })
}

/// One that waits for a moment, as exactly as the system can.
pub struct Timer(axiokyn_base::win::Handle);

impl Timer {
    pub fn new() -> Option<Self> {
        const EXACT: u32 = 2;
        const ALL: u32 = 0x1f0003;
        // SAFETY: numbers only. (Old systems have no exact ones.)
        let make = |how| unsafe { CreateWaitableTimerExW(null_mut(), std::ptr::null(), how, ALL) };
        axiokyn_base::win::Handle::new(make(EXACT)).or_else(|| axiokyn_base::win::Handle::new(make(0))).map(Self)
    }
    /// From now.
    pub fn set(&self, time: std::time::Duration) -> bool {
        // In tenths of a millionth; less than zero is from now.
        let when = -(time.as_nanos().div_ceil(100).min(i64::MAX as u128) as i64).max(1);
        // SAFETY: it reads the time.
        unsafe { SetWaitableTimer(self.0.0, &when, 0, null_mut(), null_mut(), 0) != 0 }
    }
    pub fn handle(&self) -> P {
        self.0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_are_as_large_as_the_system_says() {
        assert_eq!(size_of::<MinMax>(), 40);
        assert_eq!(size_of::<Monitor>(), 104);
        assert_eq!(size_of::<Track>(), 24);
        assert_eq!(size_of::<Touch>(), 48);
        assert_eq!(size_of::<Blur>(), 24);
        assert_eq!(size_of::<Composition>(), 28);
        assert_eq!(size_of::<Candidates>(), 32);
        assert_eq!(size_of::<KeyInput>(), 40);
        assert_eq!(size_of::<Bar>(), 48);
    }

    #[test]
    fn the_screen_is_known() {
        let (_, m) = monitor(null_mut()).unwrap();
        assert!(m.all.size()[0] > 0 && m.work.size()[1] <= m.all.size()[1]);
        let t = Timer::new().unwrap();
        assert!(t.set(std::time::Duration::from_millis(1)));
    }
}
