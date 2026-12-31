//! Every piece that comes made, in a skin and its light one:
//! `cargo run -p axiokyn-view --example pieces`. With `--picture FILE.png
//! [SKIN]`, only a picture of them.

use axiokyn_kit::{AppInfo, fonts, startup};
use axiokyn_view::component::controls::*;
use axiokyn_view::component::input::{Input, InputState, Textarea, TextareaState};
use axiokyn_view::component::slider::{Slider, SliderState};
use axiokyn_view::component::{Sizable, Theme};
use axiokyn_view::look::{self, Density, Kind, Style, TitleButton, TitleButtons, size as sizes};
use axiokyn_view::prelude::*;
use axiokyn_view::stage::Stage;
use axiokyn_view::*;
use std::borrow::Cow;

static APP: AppInfo = AppInfo { id: "com.example.Pieces", name: "Pieces", binary: "pieces", ..AppInfo::NONE };

struct Files;
impl AssetSource for Files {
    fn load(&self, name: &str) -> Option<Cow<'static, [u8]>> {
        let bytes: &[u8] = match name {
            "folder.svg" => include_bytes!("../../kit/icons/folder.svg"),
            "trash.svg" => include_bytes!("../../kit/icons/trash.svg"),
            "copy.svg" => include_bytes!("../../kit/icons/copy.svg"),
            _ => return None,
        };
        Some(Cow::Borrowed(bytes))
    }
}

struct Pieces {
    on: bool,
    tick: bool,
    chosen: usize,
    page: usize,
    field: Entity<InputState>,
    small: Entity<InputState>,
    notes: Entity<TextareaState>,
    amount: Entity<SliderState>,
}

impl Pieces {
    fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            on: true,
            tick: true,
            chosen: 1,
            page: 0,
            field: cx.new(|cx| InputState::new(w, cx).placeholder("What is it called?")),
            small: cx.new(|cx| InputState::new(w, cx).default_value("Already written")),
            notes: cx.new(|cx| TextareaState::new(w, cx).placeholder("And what it is for").auto_grow(2, 6)),
            amount: cx.new(|_| SliderState::new().min(0.0).max(100.0).default_value(40.0)),
        }
    }
}

fn line() -> Div {
    div().flex().items_center().gap(px(10.0))
}

impl Render for Pieces {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = Theme::global(cx).style.clone();
        let kinds =
            [("Plain", Kind::Plain), ("Primary", Kind::Primary), ("Danger", Kind::Danger), ("Quiet", Kind::Quiet)];
        let row = |small: bool, enabled: bool| {
            line().children(kinds.map(|(name, kind)| {
                button(format!("{name}{small}{enabled}"), name)
                    .icon("folder.svg")
                    .kind(kind)
                    .small(small)
                    .enabled(enabled)
                    .paint(&s)
            }))
        };
        let me = cx.entity();
        let (pick, turn) = (me.clone(), me.clone());
        let segments = segmented("part", ["One", "Two", "Three"].map(Choice::new).into(), Some(self.chosen), &s, {
            move |i, _, cx| {
                pick.update(cx, |me, cx| {
                    me.chosen = i;
                    cx.notify();
                })
            }
        });
        let pages =
            ["Files", "History", "Settings"].map(|n| Choice { icon: Some("copy.svg".into()), ..Choice::new(n) });
        let pages = tabs("page", pages.into(), self.page, &s, move |i, _, cx| {
            turn.update(cx, |me, cx| {
                me.page = i;
                cx.notify();
            })
        });
        let titles = TitleButtons::ALL.map(|(_, way)| {
            title_buttons(way).children(
                [TitleButton::Minimize, TitleButton::Maximize, TitleButton::Close]
                    .map(|which| title_button(way, which, w.is_maximized(), 0.0, 1.0, w, &s)),
            )
        });
        let lines = menu(&s)
            .w(px(220.0))
            .child(menu_row("open", MenuRow { icon: Some("folder.svg".into()), ..MenuRow::new("Open") }, &s))
            .child(menu_row("same", MenuRow { checked: true, ..MenuRow::new("Chosen") }, &s))
            .child(menu_row("off", MenuRow { enabled: false, column: true, ..MenuRow::new("Not now") }, &s))
            .child(menu_line(&s))
            .child(menu_row(
                "gone",
                MenuRow { danger: true, icon: Some("trash.svg".into()), ..MenuRow::new("Remove") },
                &s,
            ));
        let tick = if self.tick { Tick::On } else { Tick::Off };
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .p(px(20.0))
            .bg(s.pane)
            .text_color(s.text)
            .text_size(px(sizes::TEXT))
            .font_family("Inter")
            .child(row(false, true))
            .child(row(true, true))
            .child(row(false, false))
            .child(
                line()
                    .child(icon_button("a", "copy.svg").paint(&s))
                    .child(icon_button("b", "copy.svg").active(true).paint(&s))
                    .child(icon_button("c", "copy.svg").enabled(false).paint(&s))
                    .child(switch("on", self.on, true, &s).on_click(cx.listener(|me, _, _, cx| {
                        me.on ^= true;
                        cx.notify();
                    })))
                    .child(switch("off", false, true, &s))
                    .child(switch("no", true, false, &s))
                    .child(check_box("tick", tick, true, &s).on_click(cx.listener(|me, _, _, cx| {
                        me.tick ^= true;
                        cx.notify();
                    })))
                    .child(check_box("partly", Tick::Partly, true, &s))
                    .child(check_box("empty", Tick::Off, true, &s))
                    .child(badge("NEW", s.accent, &s))
                    .child(badge("12", s.good, &s))
                    .child(badge("failed", s.bad, &s)),
            )
            .child(segments)
            .child(pages)
            .child(line().child(Input::new(&self.field)).child(Input::new(&self.small).small()))
            .child(Textarea::new(&self.notes))
            .child(Slider::new(&self.amount))
            .child(line().gap(px(18.0)).children(titles))
            .child(lines)
    }
}

fn start(cx: &mut App, style: Style) -> Result<WindowId, axiokyn_gui::ScreenError> {
    fonts::FONTS.iter().for_each(|&(.., file)| cx.add_font(file));
    Theme::update(cx, |t| t.style = style);
    let size = size(px(640.0), px(760.0));
    let options = WindowOptions {
        title: "Pieces".into(),
        bounds: WindowBounds::Windowed(Bounds { origin: point(px(0.0), px(0.0)), size }),
        least: None,
        resizable: true,
    };
    cx.open_window(options, |window, cx| cx.new(|cx| Pieces::new(window, cx)))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    startup::begin(&APP);
    let asked: Vec<String> = std::env::args().skip(1).collect();
    let skin = asked.get(2).map_or("Axiokyn", String::as_str);
    let style = Style::of(look::skin(skin), None, Density::Comfortable);
    if asked.first().is_some_and(|a| a == "--picture") {
        let s = Stage::new(Files)?;
        s.update(|cx| start(cx, style))?;
        s.resize([640.0, 760.0], 1.0);
        s.draw();
        s.draw();
        let (w, h, bytes) = s.picture();
        std::fs::write(&asked[1], axiokyn_base::png::write(w, h, &bytes))?;
        return Ok(());
    }
    application(&APP).with_assets(Files).run(|cx| {
        if let Err(e) = start(cx, style) {
            eprintln!("{e}");
            cx.quit();
        }
        cx.on_window_closed(|cx, _| cx.quit()).detach();
    })?;
    Ok(())
}
