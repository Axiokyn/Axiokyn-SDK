//! What goes from one program to another: what is copied, what is only
//! selected, for the middle button, and the files that are dragged.

use super::{Wayland, Window};
use crate::field::{self, Clipboard};
use crate::native::{Event, sys};
use axiokyn_base::wayland::protocol::*;
use std::cell::RefCell;
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

/// How a text is asked for, first the ones that say how it is written.
const TEXT: [&str; 5] = ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain", "TEXT", "STRING"];
const FILES: &str = "text/uri-list";
/// Whoever has it may not answer.
const PATIENCE: Duration = Duration::from_secs(2);
/// More than this is not a text to paste.
const MOST: usize = 256 << 20;

/// The two protocols say the same things with other names.
trait Offered: Copy + 'static {
    fn ask(self, kind: &str, to: BorrowedFd);
    fn end(self);
}
impl Offered for WlDataOffer {
    fn ask(self, kind: &str, to: BorrowedFd) {
        self.receive(kind, to);
    }
    fn end(self) {
        self.destroy();
    }
}
impl Offered for ZwpPrimarySelectionOfferV1 {
    fn ask(self, kind: &str, to: BorrowedFd) {
        self.receive(kind, to);
    }
    fn end(self) {
        self.destroy();
    }
}

/// Something of another program, and the ways it can be had.
struct Offer<O: Offered> {
    it: O,
    kinds: RefCell<Vec<String>>,
}

impl<O: Offered> Offer<O> {
    fn new(it: O) -> Rc<Self> {
        Rc::new(Self { it, kinds: RefCell::default() })
    }
    fn can_be(&self, kind: String) {
        let mut all = self.kinds.borrow_mut();
        if all.len() < 256 {
            all.push(kind);
        }
    }
    fn has(&self, kind: &str) -> bool {
        self.kinds.borrow().iter().any(|k| k == kind)
    }

    /// Where it will be read from.
    fn read(&self, d: &Wayland, kind: &str) -> Option<File> {
        let (from, to) = std::io::pipe().ok()?;
        self.it.ask(kind, to.as_fd());
        d.display.flush().ok()?;
        Some(File::from(OwnedFd::from(from)))
    }

    fn text(&self, d: &Wayland) -> Option<String> {
        let kind = TEXT.iter().find(|k| self.has(k))?;
        Some(String::from_utf8_lossy(&self.whole(d, kind)?).replace("\r\n", "\n"))
    }
    /// All of it, that way.
    fn whole(&self, d: &Wayland, kind: &str) -> Option<Vec<u8>> {
        let mut from = self.read(d, kind)?;
        let mut all = Vec::new();
        let mut until = Instant::now() + PATIENCE;
        while all.len() < MOST {
            if !sys::wait(&[(from.as_raw_fd(), false)], Some(sys::soon(until))).ok()?[0] {
                if Instant::now() >= until {
                    return None;
                }
                continue;
            }
            match some_of(&mut from, &mut all) {
                Some(true) => until = Instant::now() + PATIENCE,
                Some(false) => break,
                None => return None,
            }
        }
        Some(all)
    }
}

impl<O: Offered> Drop for Offer<O> {
    fn drop(&mut self) {
        self.it.end();
    }
}

/// What there is now of a file. Whether there may be more, nothing if it
/// failed.
fn some_of(from: &mut File, to: &mut Vec<u8>) -> Option<bool> {
    let mut some = [0; 65536];
    match from.read(&mut some) {
        Ok(0) => Some(false),
        Ok(n) => {
            to.extend_from_slice(&some[..n]);
            Some(true)
        }
        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => Some(true),
        Err(_) => None,
    }
}

/// Gives it to whoever asked, however long it takes them.
fn give(what: &[u8], to: OwnedFd) {
    let what: Box<[u8]> = what.into();
    let _ = std::thread::Builder::new().name("copying".into()).spawn(move || {
        let _ = File::from(to).write_all(&what);
    });
}

/// Something of this program, as a text and in other ways.
struct Has {
    text: Option<String>,
    ways: Vec<field::Data>,
}
impl Has {
    fn give(&self, kind: &str, to: OwnedFd) {
        let way = self.ways.iter().find(|w| w.0 == kind).map(|w| &w.1[..]);
        give(way.or(self.text.as_deref().map(str::as_bytes)).unwrap_or_default(), to);
    }
}

/// What this program offers to the others.
enum Mine {
    Copied(Rc<Has>, WlDataSource),
    Selected(Rc<Has>, ZwpPrimarySelectionSourceV1),
}
impl Mine {
    fn has(&self) -> &Has {
        match self {
            Self::Copied(h, _) | Self::Selected(h, _) => h,
        }
    }
}
impl Drop for Mine {
    fn drop(&mut self) {
        match self {
            Self::Copied(_, s) => s.destroy(),
            Self::Selected(_, s) => s.destroy(),
        }
    }
}

/// Files over a window.
struct Drag {
    window: Weak<Window>,
    offer: Rc<Offer<WlDataOffer>>,
    /// While they are being read.
    from: Option<File>,
    read: Vec<u8>,
    files: Vec<PathBuf>,
    dropped: bool,
}

pub struct Data {
    device: Option<WlDataDevice>,
    selections: Option<ZwpPrimarySelectionDeviceV1>,
    it: Rc<Inside>,
}

#[derive(Default)]
struct Inside {
    desktop: Weak<Wayland>,
    /// The last one the desktop spoke of, until it says what it is for.
    coming: RefCell<Option<Rc<Offer<WlDataOffer>>>>,
    copied: RefCell<Option<Rc<Offer<WlDataOffer>>>>,
    coming_selected: RefCell<Option<Rc<Offer<ZwpPrimarySelectionOfferV1>>>>,
    selected: RefCell<Option<Rc<Offer<ZwpPrimarySelectionOfferV1>>>>,
    /// First what was copied, then what is selected.
    mine: [RefCell<Option<Mine>>; 2],
    drag: RefCell<Option<Drag>>,
    out: RefCell<Option<Out>>,
}

/// The files of this program that are being dragged, and from where.
struct Out {
    source: WlDataSource,
    from: Weak<Window>,
}
impl Drop for Out {
    fn drop(&mut self) {
        self.source.destroy();
    }
}

impl Data {
    pub fn new(d: &Wayland, seat: WlSeat) -> Self {
        let it = Rc::new(Inside { desktop: d.me.clone(), ..Inside::default() });
        let device = d.copies.map(|c| c.get_data_device(seat));
        let selections = d.selections.map(|c| c.get_device(seat));
        if let Some(device) = device {
            let me = Rc::downgrade(&it);
            device.listen(move |e| {
                if let Some(i) = me.upgrade() {
                    i.event(e);
                }
            });
        }
        if let Some(s) = selections {
            let me = Rc::downgrade(&it);
            s.listen(move |e| {
                let Some(i) = me.upgrade() else { return };
                match e {
                    ZwpPrimarySelectionDeviceV1Event::DataOffer { offer: Some(o) } => {
                        let offer = Offer::new(o);
                        let w = Rc::downgrade(&offer);
                        o.listen(move |ZwpPrimarySelectionOfferV1Event::Offer { mime_type }| {
                            if let Some(o) = w.upgrade() {
                                o.can_be(mime_type);
                            }
                        });
                        i.coming_selected.replace(Some(offer));
                    }
                    ZwpPrimarySelectionDeviceV1Event::Selection { id } => {
                        let o = i.coming_selected.take().filter(|o| Some(o.it) == id);
                        i.selected.replace(o);
                    }
                    ZwpPrimarySelectionDeviceV1Event::DataOffer { offer: None } => {}
                }
            });
        }
        Self { device, selections, it }
    }

    /// The seat goes away.
    pub fn end(&self) {
        let i = &self.it;
        (i.coming.take(), i.copied.take(), i.drag.take(), i.out.take());
        (i.coming_selected.take(), i.selected.take(), i.mine[0].take(), i.mine[1].take());
        self.device.iter().for_each(|d| d.release());
        self.selections.iter().for_each(|d| d.destroy());
    }

    pub fn forget(&self, w: &Window) {
        let mut drag = self.it.drag.borrow_mut();
        if drag.as_ref().is_some_and(|d| std::ptr::eq(d.window.as_ptr(), w)) {
            *drag = None;
        }
    }

    fn text(&self, d: &Wayland, selected: bool) -> Option<String> {
        let i = &self.it;
        if let Some(m) = &*i.mine[usize::from(selected)].borrow() {
            return m.has().text.clone();
        }
        if selected {
            let o = i.selected.borrow().clone();
            o?.text(d)
        } else {
            let o = i.copied.borrow().clone();
            o?.text(d)
        }
    }

    fn data(&self, d: &Wayland, kinds: &[&str]) -> Option<field::Data> {
        let i = &self.it;
        if let Some(m) = &*i.mine[0].borrow() {
            return kinds.iter().find_map(|k| m.has().ways.iter().find(|w| w.0 == *k)).cloned();
        }
        let o = i.copied.borrow().clone()?;
        let kind = kinds.iter().find(|k| o.has(k))?;
        Some((kind.to_string(), o.whole(d, kind)?))
    }

    fn set(&self, d: &Wayland, serial: u32, selected: bool, has: Has) {
        let (i, has) = (&self.it, Rc::new(has));
        let me = Rc::downgrade(i);
        let given = has.clone();
        let texts = TEXT.iter().copied().filter(|_| has.text.is_some());
        let kinds = has.ways.iter().map(|w| &*w.0).chain(texts);
        // It goes when another program copies something.
        let gone = move |i: &Inside| drop(i.mine[usize::from(selected)].take());
        if selected {
            let Some((c, device)) = d.selections.zip(self.selections) else { return };
            let s = c.create_source();
            kinds.for_each(|k| s.offer(k));
            s.listen(move |e| match e {
                ZwpPrimarySelectionSourceV1Event::Send { mime_type, fd } => given.give(&mime_type, fd),
                ZwpPrimarySelectionSourceV1Event::Cancelled => {
                    let i = me.upgrade().filter(|i| i.owns(true, s.0));
                    i.iter().for_each(|i| gone(i));
                }
            });
            device.set_selection(Some(s), serial);
            i.mine[1].replace(Some(Mine::Selected(has, s)));
        } else {
            let Some((c, device)) = d.copies.zip(self.device) else { return };
            let s = c.create_data_source();
            kinds.for_each(|k| s.offer(k));
            s.listen(move |e| match e {
                WlDataSourceEvent::Send { mime_type, fd } => given.give(&mime_type, fd),
                WlDataSourceEvent::Cancelled => {
                    let i = me.upgrade().filter(|i| i.owns(false, s.0));
                    i.iter().for_each(|i| gone(i));
                }
                _ => {}
            });
            device.set_selection(Some(s), serial);
            i.mine[0].replace(Some(Mine::Copied(has, s)));
        }
        let _ = d.display.flush();
    }

    /// The button is down on that window: from here on the desktop has the
    /// mouse, and these files with it. Whether it could be.
    pub fn drag_files(&self, d: &Wayland, w: &Window, serial: u32, all: &[PathBuf]) -> bool {
        let Some((c, device)) = d.copies.zip(self.device).filter(|_| !all.is_empty()) else { return false };
        let (s, list) = (c.create_data_source(), Rc::<str>::from(axiokyn_base::url::file_list(all)));
        s.offer(FILES);
        if s.0.version() >= 3 {
            s.set_actions(WlDataDeviceManager::DND_ACTION_COPY | WlDataDeviceManager::DND_ACTION_MOVE);
        }
        let me = Rc::downgrade(&self.it);
        let ended = move |taken| {
            let Some(i) = me.upgrade() else { return };
            // (Out of the cell before it goes.)
            let out = i.out.borrow_mut().take_if(|o| o.source.0 == s.0);
            if let Some(w) = out.and_then(|o| o.from.upgrade()) {
                w.tell(Event::FilesTaken(taken));
            }
        };
        s.listen(move |e| match e {
            WlDataSourceEvent::Send { fd, .. } => give(list.as_bytes(), fd),
            WlDataSourceEvent::DndFinished => ended(true),
            WlDataSourceEvent::Cancelled => ended(false),
            _ => {}
        });
        let from = d.window_of(Some(w.surface)).map(|w| Rc::downgrade(&w)).unwrap_or_default();
        let old = self.it.out.replace(Some(Out { source: s, from }));
        drop(old);
        device.start_drag(Some(s), w.surface, None, serial);
        let _ = d.display.flush();
        true
    }

    /// The files that are being dragged, while they are read.
    pub fn coming_file(&self) -> Option<i32> {
        Some(self.it.drag.borrow().as_ref()?.from.as_ref()?.as_raw_fd())
    }
    pub fn read_files(&self, d: &Wayland) {
        let mut drag = self.it.drag.borrow_mut();
        let Some(g) = &mut *drag else { return };
        let Some(from) = &mut g.from else { return };
        if some_of(from, &mut g.read) == Some(true) && g.read.len() < MOST {
            return;
        }
        g.from = None;
        g.files = axiokyn_base::url::local_files(&String::from_utf8_lossy(&std::mem::take(&mut g.read)));
        if g.dropped {
            let g = drag.take();
            g.iter().for_each(|g| g.end(d));
        } else if let Some(w) = g.window.upgrade() {
            d.events.push(w.id, Event::FilesOver(g.files.clone()));
        }
    }
}

impl Drag {
    /// It was dropped, and it is known what it is.
    fn end(&self, d: &Wayland) {
        if self.offer.it.0.version() >= 3 {
            self.offer.it.finish();
        }
        if let Some(w) = self.window.upgrade() {
            d.events.push(w.id, Event::FilesDropped(self.files.clone()));
        }
    }
}

impl Inside {
    /// Whether what is offered now is that one.
    fn owns(&self, selected: bool, it: axiokyn_base::wayland::client::Object) -> bool {
        self.mine[usize::from(selected)].borrow().as_ref().is_some_and(|m| match m {
            Mine::Copied(_, s) => s.0 == it,
            Mine::Selected(_, s) => s.0 == it,
        })
    }

    fn event(&self, e: WlDataDeviceEvent) {
        use WlDataDeviceEvent as E;
        let Some(d) = self.desktop.upgrade() else { return };
        match e {
            E::DataOffer { id: Some(o) } => {
                let offer = Offer::new(o);
                let w = Rc::downgrade(&offer);
                o.listen(move |e| {
                    if let (WlDataOfferEvent::Offer { mime_type }, Some(o)) = (e, w.upgrade()) {
                        o.can_be(mime_type);
                    }
                });
                self.coming.replace(Some(offer));
            }
            E::Selection { id } => {
                let o = self.coming.take().filter(|o| Some(o.it) == id);
                self.copied.replace(o);
            }
            E::Enter { serial, surface, x, y, id } => {
                let Some(offer) = self.coming.take().filter(|o| Some(o.it) == id) else { return };
                let window = d.window_of(surface).filter(|_| offer.has(FILES));
                let Some(w) = window else { return offer.it.accept(serial, None) };
                offer.it.accept(serial, Some(FILES));
                if offer.it.0.version() >= 3 {
                    let copy = WlDataDeviceManager::DND_ACTION_COPY;
                    offer.it.set_actions(copy, copy);
                }
                // Now, so that it can be said what will be done with them.
                let from = offer.read(&d, FILES);
                d.events.push(w.id, Event::FilesOver(Vec::new()));
                d.events.push(w.id, Event::FilesAt([x, y].map(|v| v * w.scale())));
                self.drag.replace(Some(Drag {
                    window: Rc::downgrade(&w),
                    offer,
                    from,
                    read: Vec::new(),
                    files: Vec::new(),
                    dropped: false,
                }));
            }
            E::Motion { x, y, .. } => {
                if let Some(w) = self.drag.borrow().as_ref().and_then(|g| g.window.upgrade()) {
                    d.events.push(w.id, Event::FilesAt([x, y].map(|v| v * w.scale())));
                }
            }
            E::Leave => {
                // After it was dropped it also leaves.
                let mut drag = self.drag.borrow_mut();
                if let Some(g) = drag.take_if(|g| !g.dropped) {
                    if let Some(w) = g.window.upgrade() {
                        d.events.push(w.id, Event::FilesLeft);
                    }
                }
            }
            E::Drop => {
                let mut drag = self.drag.borrow_mut();
                let Some(g) = &mut *drag else { return };
                g.dropped = true;
                if g.from.is_none() {
                    let g = drag.take();
                    g.iter().for_each(|g| g.end(&d));
                }
            }
            _ => {}
        }
    }
}

/// The clipboard of the desktop.
pub struct Pocket(pub Weak<Wayland>);

impl Clipboard for Pocket {
    fn text(&self, primary: bool) -> Option<String> {
        let d = self.0.upgrade()?;
        d.seat()?.data.text(&d, primary)
    }
    fn set_text(&self, primary: bool, text: &str) {
        if let Some(d) = self.0.upgrade() {
            if let Some(s) = d.seat() {
                s.data.set(&d, s.serial.get(), primary, Has { text: Some(text.into()), ways: Vec::new() });
            }
        }
    }
    fn data(&self, kinds: &[&str]) -> Option<field::Data> {
        let d = self.0.upgrade()?;
        d.seat()?.data.data(&d, kinds)
    }
    fn set_data(&self, text: Option<&str>, ways: Vec<field::Data>) {
        if let Some(d) = self.0.upgrade() {
            if let Some(s) = d.seat() {
                s.data.set(&d, s.serial.get(), false, Has { text: text.map(Into::into), ways });
            }
        }
    }
}
