//! The media controls of Windows, of a window of the app that nobody sees:
//! next to the volume, the lock screen and the keyboard's keys.

use super::{Command, Playing, Repeat, Shared, State, Tell, lock};
use axiokyn_base::call;
use axiokyn_base::win::com::{Answer, Apartment, BAD_POINTER, Com, FAILED, FINE, Faces, Guid, Object, check};
use axiokyn_base::win::runtime::{ANY_THREAD, Text, create, factory};
use axiokyn_base::win::window::{FREE, Hidden};
use axiokyn_base::win::{P, wide};
use std::cell::RefCell;
use std::ffi::c_void;
use std::path::Path;
use std::ptr::null_mut;
use std::rc::Rc;
use std::time::Duration;

const CONTROLS: Guid = Guid::new(0x99fa3ff4_1742_42a6_902e_087d41f965ec);
const MORE: Guid = Guid::new(0xea98d2f6_7f3c_4af2_a586_72889808efb1);
const OF_WINDOW: Guid = Guid::new(0xddb0472d_c911_4a1f_86d9_dc3d71a95f5a);
const ALBUM: Guid = Guid::new(0x00368462_97d3_44b9_b00f_008afcefaf18);
const TIMES: Guid = Guid::new(0x5125316a_c3a2_475b_8507_93534dc88f15);
const STREAM: Guid = Guid::new(0x905a0fe1_bc53_11df_8c49_001e4fc686da);
const FROM_STREAM: Guid = Guid::new(0x857309dc_3fbf_4e7d_986f_ef3b1a07a964);

#[link(name = "shcore", kind = "raw-dylib")]
unsafe extern "system" {
    fn CreateRandomAccessStreamOnFile(path: *const u16, how: u32, face: *const Guid, out: *mut P) -> Answer;
}

pub struct Media(Option<Hidden>);

impl Media {
    pub fn new(now: Shared, tell: Tell) -> Self {
        let window = Hidden::new(move |window| {
            let apartment = Apartment::new();
            let controls = Controls::new(window, &tell)
                .inspect_err(|e| eprintln!("media: Windows has no controls for it ({e:#x})"))
                .ok()?;
            let shown = RefCell::new(None);
            Some(Rc::new(move |what, moved, _| {
                let _ = &apartment;
                (what == FREE).then(|| {
                    let now = lock(&now);
                    let (new, at) = (now.it.clone(), now.at());
                    drop(now);
                    let old = shown.replace(new.clone());
                    if let Err(e) = controls.show(old.as_ref(), new.as_ref(), at, moved != 0) {
                        eprintln!("media: {e:#x}");
                    }
                    0
                })
            }))
        });
        Self(window)
    }

    pub fn changed(&self, old: Option<&Playing>, new: Option<&Playing>, moved: bool) {
        // (Where it is goes on by itself.)
        let same = match (old, new) {
            (Some(old), Some(new)) => Playing { at: new.at, ..old.clone() } == *new,
            _ => old.is_none() && new.is_none(),
        };
        if let Some(window) = self.0.as_ref().filter(|_| !same || moved) {
            window.post(FREE, moved.into(), 0);
        }
    }
}

struct Controls {
    it: Com,
    more: Com,
    /// What each event is let go of with.
    heard: [i64; 4],
}

/// Who hears one of the events: what is told, and what it asks for.
struct Heard {
    read: unsafe fn(&Com) -> Option<Command>,
    tell: Tell,
}

impl Faces<1> for Heard {
    const FACES: [(&'static [Guid], *const c_void); 1] = [(
        &[
            // The same function in all of them, with another name for each.
            Guid::new(0x0557e996_7b23_5bae_aa81_ea0d671143a4),
            Guid::new(0x44e34f15_bdc0_50a7_ace4_39e91fb753f1),
            Guid::new(0x17ecea80_27e4_5dae_abb4_c858ad1c5307),
            Guid::new(0xa6214bde_02d5_55b3_ab0d_c6031be70da1),
            ANY_THREAD,
        ],
        axiokyn_base::table!(Heard, 1, 0; hear),
    )];
}

/// SAFETY: Windows calls it with an object of ours and one of its own.
unsafe extern "system" fn hear(this: P, _: P, told: P) -> Answer {
    unsafe {
        let Some(told) = Com::lent(told) else { return BAD_POINTER };
        let me = &Object::<Heard, 1>::of::<0>(this).it;
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if let Some(command) = (me.read)(&told) {
                (me.tell)(command);
            }
        }));
    }
    FINE
}

/// Every one of them has one thing to say, by its first function.
macro_rules! said {
    ($t:ty, $name:ident => $what:expr) => {
        |told: &Com| {
            let mut $name = <$t>::default();
            // SAFETY: it writes a number of that size.
            let good = unsafe { call!(told, 6, &mut $name => *mut $t) } >= 0;
            if good { $what } else { None }
        }
    };
}

fn ticks(t: Duration) -> i64 {
    i64::try_from(t.as_nanos() / 100).unwrap_or(i64::MAX)
}

impl Controls {
    fn new(window: P, tell: &Tell) -> Result<Self, Answer> {
        let from = factory("Windows.Media.SystemMediaTransportControls", &OF_WINDOW)?;
        let mut out = null_mut();
        // SAFETY: a window of this thread, and it writes the object there.
        let it = unsafe {
            let r = call!(from, 6, window => P, &CONTROLS => *const Guid, &mut out => *mut P);
            Com::got(r, out)?
        };
        let more = it.face(&MORE)?;
        let on = |read| Object::new(Heard { read, tell: tell.clone() });
        let button = on(said!(i32, n => match n {
            0 => Some(Command::Play),
            1 => Some(Command::Pause),
            2 => Some(Command::Stop),
            6 => Some(Command::Next),
            7 => Some(Command::Previous),
            _ => None,
        }));
        let to = on(said!(i64, t => Some(Command::To(Duration::from_micros(t.max(0) as u64 / 10)))));
        let shuffle = on(said!(u8, on => Some(Command::Shuffle(on != 0))));
        let repeat = on(said!(i32, n => Some(Command::Repeat(match n {
            1 => Repeat::One,
            2 => Repeat::All,
            _ => Repeat::Off,
        }))));
        let mut heard = [0i64; 4];
        // SAFETY: the functions of both, as Microsoft writes them; the events
        // keep the objects they are given.
        unsafe {
            check(call!(it, 11, 0 => u8))?;
            // Play, stop and pause.
            check(call!(it, 13, 1 => u8))?;
            check(call!(it, 15, 1 => u8))?;
            check(call!(it, 17, 1 => u8))?;
            check(call!(it, 32, button.raw() => P, &mut heard[0] => *mut i64))?;
            // (An older one may not have the rest.)
            call!(more, 13, to.raw() => P, &mut heard[1] => *mut i64);
            call!(more, 17, shuffle.raw() => P, &mut heard[2] => *mut i64);
            call!(more, 19, repeat.raw() => P, &mut heard[3] => *mut i64);
        }
        Ok(Self { it, more, heard })
    }

    fn show(&self, old: Option<&Playing>, new: Option<&Playing>, at: Duration, moved: bool) -> Result<(), Answer> {
        let changed = |f: fn(&Playing, &Playing) -> bool| match (old, new) {
            (Some(old), Some(new)) => f(old, new),
            _ => true,
        };
        // SAFETY: the functions of the controls, with what each takes.
        unsafe {
            let Some(new) = new else {
                let _ = check(call!(self.it, 7, 0 => i32));
                return check(call!(self.it, 11, 0 => u8));
            };
            if old.is_none() {
                check(call!(self.it, 11, 1 => u8))?;
            }
            if changed(|a, b| a.next != b.next || a.previous != b.previous) {
                check(call!(self.it, 25, new.previous.into() => u8))?;
                check(call!(self.it, 27, new.next.into() => u8))?;
            }
            if changed(|a, b| a.state != b.state) {
                let state = match new.state {
                    State::Stopped => 2,
                    State::Playing => 3,
                    State::Paused => 4,
                };
                check(call!(self.it, 7, state => i32))?;
            }
            if changed(|a, b| !a.same_one(b) || a.picture != b.picture) {
                self.card(new)?;
            }
            if changed(|a, b| a.repeat != b.repeat) {
                let repeat = match new.repeat {
                    Repeat::Off => 0,
                    Repeat::One => 1,
                    Repeat::All => 2,
                };
                check(call!(self.more, 7, repeat => i32))?;
            }
            if changed(|a, b| a.shuffle != b.shuffle) {
                check(call!(self.more, 9, new.shuffle.into() => u8))?;
            }
            if moved || changed(|a, b| !a.same_one(b) || a.state != b.state) {
                let times = create("Windows.Media.SystemMediaTransportControlsTimelineProperties", &TIMES)?;
                let (at, end) = (ticks(at), ticks(new.length));
                check(call!(times, 7, 0 => i64))?;
                check(call!(times, 9, end => i64))?;
                check(call!(times, 11, 0 => i64))?;
                check(call!(times, 13, end => i64))?;
                check(call!(times, 15, at.min(end) => i64))?;
                check(call!(self.more, 12, times.raw() => P))?;
            }
        }
        Ok(())
    }

    /// Its texts and its picture.
    fn card(&self, new: &Playing) -> Result<(), Answer> {
        const MUSIC: i32 = 1;
        let mut out = null_mut();
        // SAFETY: as above.
        unsafe {
            let card = Com::got(call!(self.it, 8, &mut out => *mut P), out)?;
            check(call!(card, 16))?;
            check(call!(card, 7, MUSIC => i32))?;
            let mut out = null_mut();
            let music = Com::got(call!(card, 12, &mut out => *mut P), out)?;
            let set = |on: &Com, title: &str| (on.clone(), Text::new(title));
            let (on, text) = set(&music, &new.title);
            check(call!(on, 7, text.raw() => P))?;
            let (on, text) = set(&music, &new.artist);
            check(call!(on, 11, text.raw() => P))?;
            if let Ok(album) = music.face(&ALBUM) {
                let text = Text::new(&new.album);
                call!(album, 7, text.raw() => P);
                call!(album, 9, new.number => u32);
            }
            if let Some(Ok(picture)) = new.picture.as_deref().map(picture) {
                call!(card, 11, picture.raw() => P);
            }
            check(call!(card, 17))
        }
    }
}

/// A picture of the disk, for Windows to read when it wants.
fn picture(path: &Path) -> Result<Com, Answer> {
    let from = factory("Windows.Storage.Streams.RandomAccessStreamReference", &FROM_STREAM)?;
    let (mut stream, mut out) = (null_mut(), null_mut());
    if !path.is_file() {
        return Err(FAILED);
    }
    // SAFETY: a text that ends, and they write the objects there.
    unsafe {
        let r = CreateRandomAccessStreamOnFile(wide(path).as_ptr(), 0, &STREAM, &mut stream);
        let stream = Com::got(r, stream)?;
        Com::got(call!(from, 8, stream.raw() => P, &mut out => *mut P), out)
    }
}

impl Drop for Controls {
    fn drop(&mut self) {
        let [button, to, shuffle, repeat] = self.heard;
        // SAFETY: what each event gave.
        unsafe {
            call!(self.it, 33, button => i64);
            call!(self.more, 14, to => i64);
            call!(self.more, 18, shuffle => i64);
            call!(self.more, 20, repeat => i64);
            call!(self.it, 11, 0 => u8);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What Windows gives when a button is pressed.
    struct Pressed(i32);
    impl Faces<1> for Pressed {
        const FACES: [(&'static [Guid], *const c_void); 1] =
            [(&[ANY_THREAD], axiokyn_base::table!(Pressed, 1, 0; none, none, none, button))];
    }
    unsafe extern "system" fn none(_: P) -> Answer {
        FAILED
    }
    unsafe extern "system" fn button(this: P, out: *mut i32) -> Answer {
        unsafe { *out = Object::<Pressed, 1>::of::<0>(this).it.0 };
        FINE
    }

    #[test]
    fn a_button() {
        let (tx, rx) = std::sync::mpsc::channel();
        let tx = std::sync::Mutex::new(tx);
        let tell: Tell = std::sync::Arc::new(move |c| tx.lock().unwrap().send(c).unwrap());
        let read = said!(i32, n => (n == 6).then_some(Command::Next));
        let heard = Object::new(Heard { read, tell });
        for n in [6, 3] {
            let told = Object::new(Pressed(n));
            unsafe { assert_eq!(call!(heard, 3, null_mut() => P, told.raw() => P), FINE) };
        }
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), [Command::Next]);
        assert_eq!(ticks(Duration::from_millis(1500)), 15_000_000);
    }

    #[test]
    fn it_can_come_and_go() {
        // (There may be no controls here: then nothing happens.)
        let media = super::super::Media::new(|_| {});
        let song = Playing { title: "Song".into(), length: Duration::from_secs(9), ..Playing::default() };
        media.set(Some(song.clone()));
        media.set(Some(Playing { state: State::Playing, at: Duration::from_secs(5), ..song }));
        media.set(None);
    }
}
