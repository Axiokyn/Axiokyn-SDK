// SPDX-License-Identifier: GPL-3.0-or-later
//! Renders the window offscreen to a PNG (AXIOKYN_SCREENSHOT=file.png,
//! AXIOKYN_SCREENSHOT_SIZE=1320x840, AXIOKYN_SCREENSHOT_SCALE=1.5): for
//! checking the interface without a display. Time is made up (`pass`): two
//! runs, or two builds, are at the same instant in every frame.

use axiokyn_base::png;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use gui::platform::pictures::{Keeps, PicturePixel, PictureWindow};
use gui::platform::{Stage, WindowPlace};
use gui::{LogicalSize, PhysicalSize, ScreenError};

struct Offscreen {
    window: Rc<PictureWindow>,
}

impl Stage for Offscreen {
    fn place_for_window(&self) -> Result<Rc<dyn WindowPlace>, ScreenError> {
        Ok(self.window.clone())
    }

    fn time_since_start(&self) -> Duration {
        Duration::from_millis(CLOCK.load(Ordering::Relaxed))
    }
}

/// Milliseconds since the start.
static CLOCK: AtomicU64 = AtomicU64::new(100);

/// Time goes by.
fn pass(ms: u64) {
    CLOCK.fetch_add(ms, Ordering::Relaxed);
    gui::platform::advance_time();
}

/// Installs the offscreen platform; returns its window.
pub fn install() -> Rc<PictureWindow> {
    // AXIOKYN_SCREENSHOT_PARTIAL=1: over the frame before, only what changed,
    // as in a real window. It has to come out the same.
    let partial = std::env::var_os("AXIOKYN_SCREENSHOT_PARTIAL").is_some();
    let kind = if partial { Keeps::TheLast } else { Keeps::Nothing };
    let window = PictureWindow::new(kind);
    // AXIOKYN_RENDERER=opengl|vulkan: painted by the graphics card.
    if let Some(kind) = std::env::var("AXIOKYN_RENDERER").ok().and_then(|v| v.parse().ok()) {
        let start = std::time::Instant::now();
        let card = window.paint_with(kind).unwrap_or_else(|e| panic!("{e}"));
        eprintln!("painted by {kind:?} {card}, ready in {} ms", start.elapsed().as_millis());
    }
    gui::platform::set_stage(Box::new(Offscreen { window: window.clone() })).expect("platform");
    window
}

/// Lays out, lets timers and animations settle, and saves a frame.
pub fn capture(window: &PictureWindow, path: &str) {
    let said = std::env::var("AXIOKYN_SCREENSHOT_SIZE")
        .ok()
        .and_then(|s| s.split_once('x').and_then(|(a, b)| Some(LogicalSize::new(a.parse().ok()?, b.parse().ok()?))));
    let scale: f32 = std::env::var("AXIOKYN_SCREENSHOT_SCALE").ok().and_then(|s| s.parse().ok()).unwrap_or(1.0);
    // The one that was said, or that or as near to it as the window can be.
    let wanted = || said.unwrap_or_else(|| window.fit(LogicalSize::new(1320.0, 840.0))).to_physical(scale);
    window.tell_event(gui::platform::WindowEvent::ScaleFactorChanged { scale_factor: scale });
    let PhysicalSize { width: mut pw, height: mut ph } = wanted();
    window.set_size(PhysicalSize::new(pw, ph));
    let mut buffer = vec![PicturePixel::default(); (pw * ph) as usize];
    // AXIOKYN_SCREENSHOT_EVENTS="move:x,y;click:x,y;rclick:x,y;press:x,y": the pointer
    // moved / clicked there (logical pixels) once the window is laid out.
    let events = std::env::var("AXIOKYN_SCREENSHOT_EVENTS").unwrap_or_default();
    // AXIOKYN_SCREENSHOT_FILM="folder,step,frames": from the events on, every
    // frame is also saved there, a step (ms) after the one before.
    let film = std::env::var("AXIOKYN_SCREENSHOT_FILM").ok();
    let film = film.as_deref().and_then(|v| {
        let mut parts = v.rsplitn(3, ',');
        let frames: u32 = parts.next()?.parse().ok()?;
        let step: u64 = parts.next()?.parse().ok()?;
        Some((parts.next()?, step, frames))
    });
    let (step, frames) = film.map_or((20, 30), |(_, step, frames)| (step, 10 + frames));
    // "wait:ms" between two events: the frames of that time are drawn.
    let mut events = events.split(';').filter(|e| !e.is_empty()).peekable();
    let mut wait = 0u64;
    gui::platform::advance_time();
    let mut frame = 0;
    while frame < frames || events.peek().is_some() {
        while frame >= 10 && wait == 0 {
            let Some(event) = events.next() else { break };
            match event.strip_prefix("wait:") {
                Some(ms) => wait = ms.trim().parse().unwrap_or(0),
                None => do_event(window, event),
            }
        }
        // Its limits may be others, with what is in it.
        let now = wanted();
        if (now.width, now.height) != (pw, ph) {
            (pw, ph) = (now.width, now.height);
            window.set_size(now);
            buffer = vec![PicturePixel::default(); (pw * ph) as usize];
        }
        window.request_redraw();
        window.draw_if_wanted(|renderer| {
            renderer.render(&mut buffer, pw as usize);
        });
        if let (Some((folder, ..)), 10..) = (film, frame) {
            save(&buffer, pw, ph, &format!("{folder}/{:03}.png", frame - 10));
        }
        let ms = if frame < 10 { 20 } else { step };
        wait = wait.saturating_sub(if frame < 10 { 0 } else { ms });
        pass(ms);
        frame += 1;
    }
    save(&buffer, pw, ph, path);
    if std::env::var_os("AXIOKYN_SCREENSHOT_CARDS").is_some() {
        compare(window, &buffer, pw as usize, path);
    }
    // AXIOKYN_SCREENSHOT_TIMES=200: how long painting all of it takes, so
    // many times.
    if let Some(n) = std::env::var("AXIOKYN_SCREENSHOT_TIMES").ok().and_then(|n| n.parse().ok()) {
        let [own, all] = window.time(n).map(|d| d.as_secs_f64() * 1000.0);
        eprintln!("{pw}x{ph}: {own:.3} ms a frame here, {all:.3} ms until it is done");
    }
}

/// AXIOKYN_SCREENSHOT_CARDS=1: OpenGL and Vulkan paint the same picture, which
/// has to come out as the processor's but for what each one rounds.
fn compare(window: &PictureWindow, want: &[PicturePixel], width: usize, path: &str) {
    use gui::Renderer::{OpenGl, Vulkan};
    for kind in [OpenGl, Vulkan] {
        let card = match window.paint_with(kind) {
            Ok(card) => card,
            Err(e) => {
                eprintln!("{kind:?}: not compared, {e}");
                continue;
            }
        };
        let mut got = vec![PicturePixel::default(); want.len()];
        window.request_redraw();
        window.draw_if_wanted(|r| r.render(&mut got, width));
        let far = |a: &PicturePixel, b: &PicturePixel| {
            let all = [(a.red, b.red), (a.green, b.green), (a.blue, b.blue), (a.alpha, b.alpha)];
            all.iter().map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0)
        };
        let most = got.iter().zip(want).map(|(a, b)| far(a, b)).max().unwrap_or(0);
        let others = got.iter().zip(want).filter(|(a, b)| a != b).count();
        eprintln!("{kind:?}: {others} pixels are others, by {most} of 255 at most ({card})");
        if most > 3 {
            save(&got, width as u32, (want.len() / width) as u32, &format!("{path}.{kind:?}.png"));
            std::process::exit(1);
        }
    }
    window.paint_with(gui::Renderer::Memory).expect("memory is always there");
}

fn save(buffer: &[PicturePixel], pw: u32, ph: u32, path: &str) {
    let rgba: Vec<u8> = buffer
        .iter()
        .flat_map(|p| {
            let a = p.alpha as u32;
            let un = |c: u8| if a == 0 { 0 } else { ((c as u32 * 255 + a / 2) / a).min(255) as u8 };
            [un(p.red), un(p.green), un(p.blue), p.alpha]
        })
        .collect();
    std::fs::write(path, png::write(pw, ph, &rgba)).expect("png");
}

/// One of the things AXIOKYN_SCREENSHOT_EVENTS says are done to the window
/// (docs/start.md). "ctrl+" and "shift+" before it, or before its key: held
/// meanwhile.
fn do_event(window: &PictureWindow, event: &str) {
    use gui::LogicalPosition;
    use gui::platform::{Key, MouseButton, WindowEvent as E};
    let tell = |e: E| window.tell_event(e);
    let button = MouseButton::Left;
    let (mut kind, mut at) = event.split_once(':').unwrap_or((event, ""));
    let mut held: Vec<gui::SharedText> = Vec::new();
    for (name, key) in [("ctrl+", Key::Control), ("shift+", Key::Shift)] {
        for text in [&mut kind, &mut at] {
            if let Some(rest) = text.strip_prefix(name) {
                *text = rest;
                held.push(key.into());
            }
        }
    }
    held.iter().for_each(|text| tell(E::KeyPressed { text: text.clone() }));
    let key = |text: gui::SharedText| {
        tell(E::KeyPressed { text: text.clone() });
        tell(E::KeyReleased { text });
    };
    let v: Vec<f32> = at.split(',').filter_map(|n| n.trim().parse().ok()).collect();
    let point = |i: usize| LogicalPosition::new(v[i], v[i + 1]);
    match (kind, v.len()) {
        ("key", _) => key(match at {
            "space" => " ".into(),
            "down" => Key::Down.into(),
            "up" => Key::Up.into(),
            "left" => Key::Left.into(),
            "right" => Key::Right.into(),
            "home" => Key::Home.into(),
            "end" => Key::End.into(),
            "pageup" => Key::PageUp.into(),
            "pagedown" => Key::PageDown.into(),
            "enter" => Key::Return.into(),
            "escape" => Key::Escape.into(),
            "delete" => Key::Delete.into(),
            "tab" => Key::Tab.into(),
            "menu" => Key::Menu.into(),
            other => other.into(),
        }),
        ("type", _) => at.chars().for_each(|c| key(c.into())),
        // A wheel turned there (dy px, 60 a notch, up > 0), then the time
        // an ease takes. (In a film, what it does is what is seen.)
        ("wheel", 3) => {
            let position = point(0);
            tell(E::MouseMoved { position });
            tell(E::WheelTurned { position, delta_x: 0.0, delta_y: v[2] });
            if std::env::var_os("AXIOKYN_SCREENSHOT_FILM").is_none() {
                (0..20).for_each(|_| pass(10));
            }
        }
        // Pressed at the first point, moved in steps to the second,
        // released there.
        ("drag", 4) => {
            let at = |t: f32| LogicalPosition::new(v[0] + (v[2] - v[0]) * t, v[1] + (v[3] - v[1]) * t);
            tell(E::MouseMoved { position: at(0.0) });
            tell(E::MousePressed { position: at(0.0), button });
            for step in 1..=10 {
                tell(E::MouseMoved { position: at(step as f32 / 10.0) });
                gui::platform::advance_time();
            }
            tell(E::MouseReleased { position: at(1.0), button });
        }
        ("move", 2) => tell(E::MouseMoved { position: point(0) }),
        // Pressed and never released here (as when the compositor takes
        // the drag and keeps the release), unless "release" comes after.
        ("press", 2) => {
            tell(E::MouseMoved { position: point(0) });
            tell(E::MousePressed { position: point(0), button });
            (0..2).for_each(|_| gui::platform::advance_time());
        }
        ("release", 2) => {
            tell(E::MouseMoved { position: point(0) });
            tell(E::MouseReleased { position: point(0), button });
        }
        ("click" | "rclick" | "dclick", 2) => {
            let (position, button) = (point(0), if kind == "rclick" { MouseButton::Right } else { button });
            tell(E::MouseMoved { position });
            for _ in 0..if kind == "dclick" { 2 } else { 1 } {
                tell(E::MousePressed { position, button });
                tell(E::MouseReleased { position, button });
            }
        }
        _ => eprintln!("what is \"{event}\"?"),
    }
    held.into_iter().rev().for_each(|text| tell(E::KeyReleased { text }));
    gui::platform::advance_time();
}
