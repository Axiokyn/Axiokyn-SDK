//! MPRIS, `org.mpris.MediaPlayer2`: KDE's and GNOME's players, the lock
//! screen, the media keys and `playerctl`.

use super::{Command, Playing, Repeat, Shared, State, Tell, lock};
use crate::app::{AppInfo, app};
use crate::desktop::bus::{Answer, Bus, Error, Interface, Value};
use axiokyn_base::url::{file_url, to_local_file};
use std::sync::mpsc;
use std::time::Duration;

const PATH: &str = "/org/mpris/MediaPlayer2";
const ROOT: &str = "org.mpris.MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const NOTHING: &str = "/org/mpris/MediaPlayer2/TrackList/NoTrack";

enum Order {
    /// Whether there is a player.
    There(bool),
    /// Those of its properties are others now.
    Changed(Vec<&'static str>),
    Moved,
}

/// All of it is done in a thread, which ends with this.
pub struct Media(mpsc::Sender<Order>);

impl Media {
    pub fn new(now: Shared, tell: Tell) -> Self {
        let (orders, rx) = mpsc::channel();
        let run = move || {
            // Without a player there is nothing to join.
            let first = rx.iter().find(|o| matches!(o, Order::There(true)));
            if let (Some(_), Ok(bus)) = (first, Bus::session()) {
                run(&bus, app(), &now, tell, rx);
            }
        };
        if let Err(e) = std::thread::Builder::new().name("media".into()).spawn(run) {
            eprintln!("media: {e}");
        }
        Self(orders)
    }

    pub fn changed(&self, old: Option<&Playing>, new: Option<&Playing>, moved: bool) {
        if old.is_some() != new.is_some() {
            let _ = self.0.send(Order::There(new.is_some()));
        }
        if let (Some(old), Some(new)) = (old, new) {
            let changed = different(old, new);
            if !changed.is_empty() {
                let _ = self.0.send(Order::Changed(changed));
            }
            if moved {
                let _ = self.0.send(Order::Moved);
            }
        }
    }
}

fn run(bus: &Bus, info: &AppInfo, now: &Shared, tell: Tell, orders: mpsc::Receiver<Order>) {
    bus.serve_interfaces(PATH, [root(info, &tell), player(now, &tell)]);
    let name = format!("{ROOT}.{}", info.binary);
    let mut mine: Option<String> = None;
    let mut there = |on: bool| {
        if let Some(old) = mine.take() {
            bus.leave(&old);
        }
        if on {
            // Another one of the same app: with its number, as MPRIS says.
            let other = format!("{name}.instance{}", std::process::id());
            mine = [name.clone(), other].into_iter().find(|n| bus.take(n).unwrap_or(false));
        }
    };
    there(true);
    for order in orders {
        let _ = match order {
            Order::There(on) => {
                there(on);
                Ok(())
            }
            Order::Changed(names) => {
                let all: Vec<_> = names.into_iter().map(|n| (n, value(now, n))).collect();
                let body = vec![PLAYER.into(), Value::map(all), Value::texts::<&str>([])];
                bus.signal(PATH, "org.freedesktop.DBus.Properties", "PropertiesChanged", body)
            }
            Order::Moved => bus.signal(PATH, PLAYER, "Seeked", vec![micros(lock(now).at()).into()]),
        };
    }
}

fn micros(t: Duration) -> i64 {
    i64::try_from(t.as_micros()).unwrap_or(i64::MAX)
}

/// The ones that others see change. (Not where it is: they count.)
fn different(a: &Playing, b: &Playing) -> Vec<&'static str> {
    let same = a.same_one(b) && a.picture == b.picture;
    [
        (a.state != b.state, "PlaybackStatus"),
        (a.repeat != b.repeat, "LoopStatus"),
        (a.shuffle != b.shuffle, "Shuffle"),
        (a.volume != b.volume, "Volume"),
        (!same, "Metadata"),
        (a.next != b.next, "CanGoNext"),
        (a.previous != b.previous, "CanGoPrevious"),
        (a.length.is_zero() != b.length.is_zero(), "CanSeek"),
    ]
    .into_iter()
    .filter(|d| d.0)
    .map(|d| d.1)
    .collect()
}

fn value(now: &Shared, name: &str) -> Value {
    let now = lock(now);
    let none = Playing::default();
    let it = now.it.as_ref().unwrap_or(&none);
    match name {
        "PlaybackStatus" => match it.state {
            State::Stopped => "Stopped",
            State::Paused => "Paused",
            State::Playing => "Playing",
        }
        .into(),
        "LoopStatus" => match it.repeat {
            Repeat::Off => "None",
            Repeat::All => "Playlist",
            Repeat::One => "Track",
        }
        .into(),
        "Shuffle" => it.shuffle.into(),
        "Volume" => it.volume.unwrap_or(1.0).into(),
        "Position" => micros(now.at()).into(),
        "CanGoNext" => it.next.into(),
        "CanGoPrevious" => it.previous.into(),
        "CanSeek" => (!it.length.is_zero()).into(),
        "Metadata" => {
            let mut all = vec![("mpris:trackid", Value::path(&track(now.it.is_some(), now.count)))];
            let mut text = |name, text: &str| {
                if !text.is_empty() {
                    all.push((name, text.into()));
                }
            };
            text("xesam:title", &it.title);
            text("xesam:album", &it.album);
            text("xesam:url", &it.file.as_deref().map(file_url).unwrap_or_default());
            text("mpris:artUrl", &it.picture.as_deref().map(file_url).unwrap_or_default());
            if !it.artist.is_empty() {
                all.push(("xesam:artist", Value::texts([&*it.artist])));
            }
            if !it.length.is_zero() {
                all.push(("mpris:length", micros(it.length).into()));
            }
            if it.number > 0 {
                all.push(("xesam:trackNumber", (it.number as i32).into()));
            }
            Value::map(all)
        }
        // CanPlay, CanPause, CanControl.
        _ => true.into(),
    }
}

fn track(there: bool, count: u64) -> String {
    if there { format!("/com/axiokyn/track/{count}") } else { NOTHING.into() }
}

fn root(info: &AppInfo, tell: &Tell) -> Interface {
    let does = |command: Command| {
        let tell = tell.clone();
        move |_: &_| -> Answer {
            tell(command.clone());
            Ok(vec![])
        }
    };
    let (id, name) = (info.id, info.name);
    Interface::new(ROOT)
        .method("Raise", "", "", does(Command::Raise))
        .method("Quit", "", "", does(Command::Quit))
        .property("CanRaise", || true.into())
        .property("CanQuit", || true.into())
        .property("HasTrackList", || false.into())
        .property("Identity", move || name.into())
        .property("DesktopEntry", move || id.into())
        .property("SupportedUriSchemes", || Value::texts(["file"]))
        .property("SupportedMimeTypes", || Value::texts::<&str>([]))
}

fn player(now: &Shared, tell: &Tell) -> Interface {
    let mut it = Interface::new(PLAYER);
    for (name, command) in [
        ("Play", Command::Play),
        ("Pause", Command::Pause),
        ("PlayPause", Command::Toggle),
        ("Stop", Command::Stop),
        ("Next", Command::Next),
        ("Previous", Command::Previous),
    ] {
        let tell = tell.clone();
        it = it.method(name, "", "", move |_| {
            tell(command.clone());
            Ok(vec![])
        });
    }
    let (at, say) = (now.clone(), tell.clone());
    it = it.method("Seek", "x", "", move |m| {
        let by = Duration::from_micros(m.int(0).unsigned_abs());
        let now = lock(&at);
        let length = now.it.as_ref().map_or(Duration::ZERO, |i| i.length);
        let to = if m.int(0) < 0 { now.at().saturating_sub(by) } else { now.at() + by };
        drop(now);
        // Past its end is the next one.
        let over = !length.is_zero() && to >= length;
        say(if over { Command::Next } else { Command::To(to) });
        Ok(vec![])
    });
    let (at, say) = (now.clone(), tell.clone());
    it = it.method("SetPosition", "ox", "", move |m| {
        let now = lock(&at);
        let length = now.it.as_ref().map_or(Duration::ZERO, |i| i.length);
        // Of the one that was playing, or out of it: nothing, as MPRIS says.
        let same = m.text(0) == track(now.it.is_some(), now.count);
        drop(now);
        if let (true, Ok(to)) = (same, u64::try_from(m.int(1))) {
            let to = Duration::from_micros(to);
            if length.is_zero() || to <= length {
                say(Command::To(to));
            }
        }
        Ok(vec![])
    });
    let say = tell.clone();
    it = it.method("OpenUri", "s", "", move |m| {
        say(Command::Open(to_local_file(m.text(0)).ok_or_else(|| Error::wrong("only files"))?));
        Ok(vec![])
    });
    for name in ["PlaybackStatus", "Metadata", "Position", "CanGoNext", "CanGoPrevious", "CanSeek"] {
        let now = now.clone();
        it = it.property(name, move || value(&now, name));
    }
    for name in ["CanPlay", "CanPause", "CanControl"] {
        it = it.property(name, || true.into());
    }
    for name in ["Rate", "MinimumRate", "MaximumRate"] {
        it = it.property(name, || 1.0.into());
    }
    let mut set = |name: &'static str, f: fn(&Value) -> Option<Command>| {
        let (now, tell) = (now.clone(), tell.clone());
        let old = std::mem::take(&mut it);
        it = old.settable(name, move || value(&now, name), move |v| f(v).into_iter().for_each(|c| tell(c)));
    };
    set("LoopStatus", |v| {
        Some(Command::Repeat(match v.text()? {
            "Playlist" => Repeat::All,
            "Track" => Repeat::One,
            _ => Repeat::Off,
        }))
    });
    set("Shuffle", |v| v.bool().map(Command::Shuffle));
    set("Volume", |v| v.float().filter(|v| v.is_finite()).map(|v| Command::Volume(v.clamp(0.0, 1.0))));
    it.signal("Seeked", "x")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::bus::{Signals, To};
    use crate::desktop::media::Now;
    use std::os::unix::net::UnixStream;
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    #[test]
    fn as_a_desktop_sees_it() {
        const WHO: AppInfo = AppInfo { id: "com.x.Player", binary: "player", name: "Player", ..AppInfo::NONE };
        const AT: To = To { name: "", path: PATH, interface: PLAYER };
        let (a, b) = UnixStream::pair().unwrap();
        let (desktop, mine) = (Bus::over(a).unwrap(), Bus::over(b).unwrap());
        let (tx, asked) = mpsc::channel();
        let tx = Mutex::new(tx);
        let tell: Tell = Arc::new(move |c| tx.lock().unwrap().send(c).unwrap());
        let now: Shared = Arc::new(Mutex::new(Now { it: None, since: Instant::now(), count: 0 }));
        let (orders, rx) = mpsc::channel();
        let media = Media(orders);
        let set = |new: Playing| {
            let (old, moved) = lock(&now).put(Some(new.clone()));
            media.changed(old.as_ref(), Some(&new), moved);
        };
        let (say, heard) = mpsc::channel();
        desktop.listen(Signals::default(), move |_, m| say.send((m.member.clone(), m.body.clone())).unwrap()).unwrap();
        let second = Duration::from_secs(1);
        let song = Playing {
            title: "Song".into(),
            artist: "Someone".into(),
            file: Some("/a b.flac".into()),
            length: second * 200,
            at: second * 50,
            next: true,
            volume: Some(0.5),
            ..Playing::default()
        };
        set(song.clone());
        let shared = now.clone();
        std::thread::spawn(move || run(&mine, &WHO, &shared, tell, rx));

        // (It may not be there yet.)
        let from = Instant::now();
        while desktop.property(AT, "Rate").is_err() && from.elapsed() < second * 5 {}
        let get = |name| desktop.property(AT, name).unwrap();
        assert_eq!(
            (get("Position"), get("CanGoNext"), get("CanGoPrevious")),
            (50_000_000i64.into(), true.into(), false.into())
        );
        let data = get("Metadata");
        assert_eq!(data.get("xesam:url").and_then(Value::text), Some("file:///a%20b.flac"));
        assert_eq!(data.get("mpris:trackid").and_then(Value::text), Some("/com/axiokyn/track/1"));
        assert_eq!(desktop.property(To { interface: ROOT, ..AT }, "DesktopEntry"), Ok("com.x.Player".into()));

        // What it asks for.
        let ask = |method, body| desktop.call(AT, method, body).unwrap();
        let next = || asked.recv_timeout(second * 5).unwrap();
        ask("PlayPause", vec![]);
        assert_eq!(next(), Command::Toggle);
        ask("Seek", vec![(-60_000_000i64).into()]);
        assert_eq!(next(), Command::To(Duration::ZERO));
        ask("Seek", vec![160_000_000i64.into()]);
        assert_eq!(next(), Command::Next);
        ask("SetPosition", vec![Value::path("/other"), 1i64.into()]);
        ask("SetPosition", vec![Value::path("/com/axiokyn/track/1"), 1_000_000i64.into()]);
        assert_eq!(next(), Command::To(second));
        assert!(desktop.call(AT, "OpenUri", vec!["http://x/a".into()]).is_err());
        let to = To { interface: "org.freedesktop.DBus.Properties", ..AT };
        desktop.call(to, "Set", vec![PLAYER.into(), "Volume".into(), Value::any(7.0)]).unwrap();
        assert_eq!(next(), Command::Volume(1.0));

        // What changes is told, and only that.
        while heard.try_recv().is_ok() {}
        set(Playing { state: State::Playing, ..song.clone() });
        set(Playing { state: State::Playing, ..song.clone() });
        set(Playing { state: State::Playing, at: second * 90, ..song });
        let (name, body) = heard.recv_timeout(second * 5).unwrap();
        assert_eq!((&*name, &body[1]), ("PropertiesChanged", &Value::map([("PlaybackStatus", "Playing".into())])));
        let (name, body) = heard.recv_timeout(second * 5).unwrap();
        assert!(name == "Seeked" && body[0].int().unwrap() / 1_000_000 == 90);
    }
}
