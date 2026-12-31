//! A list to write in: `cargo run -p axiokyn-view --example tasks`. With
//! `--check`, the same without a screen, as a test would.

use axiokyn_kit::{AppInfo, fonts, startup};
use axiokyn_view::component::input::{Input, InputEvent, InputState};
use axiokyn_view::prelude::*;
use axiokyn_view::stage::Stage;
use axiokyn_view::*;
use std::borrow::Cow;

static APP: AppInfo = AppInfo { id: "com.example.Tasks", name: "Tasks", binary: "tasks", ..AppInfo::NONE };

/// The pictures of the app, by their name.
struct Files;
impl AssetSource for Files {
    fn load(&self, name: &str) -> Option<Cow<'static, [u8]>> {
        const DONE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"
            fill="none" stroke="#000" stroke-width="2"><path d="M3 8l3 4 7-8"/></svg>"##;
        (name == "done.svg").then_some(Cow::Borrowed(DONE))
    }
}

struct Tasks {
    all: Vec<(SharedString, bool)>,
    new: Entity<InputState>,
    _heard: Subscription,
}

impl Tasks {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let new = cx.new(|cx| InputState::new(window, cx).placeholder("What is there to do?"));
        let _heard = cx.subscribe_in(&new, window, |me, field, e: &InputEvent, window, cx| {
            let text = field.read(cx).value();
            if matches!(e, InputEvent::PressEnter { .. }) && !text.is_empty() {
                me.all.push((text, false));
                field.update(cx, |f, cx| f.set_value("", window, cx));
                cx.notify();
            }
        });
        Self { all: Vec::new(), new, _heard }
    }

    fn row(&self, i: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let (text, done) = self.all[i].clone();
        div()
            .id(i)
            .flex()
            .items_center()
            .gap(px(8.))
            .p(px(8.))
            .rounded(px(8.))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(0x2a2f3a)))
            .on_click(cx.listener(move |me, _: &ClickEvent, _, cx| {
                me.all[i].1 = !done;
                cx.notify();
            }))
            .child(svg().path("done.svg").size(px(16.)).text_color(rgba(if done { 0x5ec98dff } else { 0x5ec98d30 })))
            .child(text)
    }
}

impl Render for Tasks {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows: Vec<_> = (0..self.all.len()).map(|i| self.row(i, cx).into_any_element()).collect();
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(16.))
            .bg(rgb(0x1b1e25))
            .text_color(rgb(0xf0f2f6))
            .font_family("Inter")
            .child(Input::new(&self.new))
            .children(rows)
    }
}

fn start(cx: &mut App) -> Result<WindowId, axiokyn_gui::ScreenError> {
    fonts::FONTS.iter().for_each(|&(.., file)| cx.add_font(file));
    let size = size(px(420.), px(520.));
    let options = WindowOptions {
        title: "Tasks".into(),
        bounds: WindowBounds::Windowed(Bounds { origin: point(px(0.), px(0.)), size }),
        least: Some(size),
        resizable: true,
    };
    cx.open_window(options, |window, cx| cx.new(|cx| Tasks::new(window, cx)))
}

fn main() -> Result<(), axiokyn_gui::ScreenError> {
    startup::begin(&APP);
    if std::env::args().any(|a| a == "--check") {
        return check();
    }
    application(&APP).with_assets(Files).run(|cx| {
        if let Err(e) = start(cx) {
            eprintln!("{e}");
            cx.quit();
        }
        cx.on_window_closed(|cx, _| cx.quit()).detach();
    })
}

fn check() -> Result<(), axiokyn_gui::ScreenError> {
    let s = Stage::new(Files)?;
    let window = s.update(start)?;
    s.resize([420., 520.], 1.);
    s.draw();
    s.click([100., 30.], MouseButton::Left);
    s.type_text("Water the plants");
    s.press_keys("enter");
    s.draw();
    let seen = s.texts(window);
    let task = seen.iter().find(|t| t.text == "Water the plants").expect("it is in the list");
    s.click(task.middle(), MouseButton::Left);
    s.draw();
    println!("{:?}", s.texts(window).iter().map(|t| &t.text).collect::<Vec<_>>());
    Ok(())
}
