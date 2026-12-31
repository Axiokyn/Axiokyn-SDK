//! A small app, used without a screen as a person would.

use axiokyn_view::component::input::{Input, InputEvent, InputState};
use axiokyn_view::component::slider::{Slider, SliderState};
use axiokyn_view::stage::Stage;
use axiokyn_view::{
    Anchor, AppContext, AssetSource, Bounds, ClickEvent, Context, Entity, FluentBuilder, FocusHandle,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, ParentElement, Render,
    StatefulInteractiveElement, Styled, Subscription, UniformListScrollHandle, Window, WindowBounds, WindowId,
    WindowOptions, anchored, deferred, div, point, px, relative, rgb, size, uniform_list,
};
use std::borrow::Cow;
use std::time::Duration;

struct NoFiles;
impl AssetSource for NoFiles {
    fn load(&self, _: &str) -> Option<Cow<'static, [u8]>> {
        None
    }
}

struct Sample {
    clicks: usize,
    field: Entity<InputState>,
    told: Vec<String>,
    keys: Vec<String>,
    focus: FocusHandle,
    rows: UniformListScrollHandle,
    open: bool,
    above: bool,
    _heard: Subscription,
}

impl Sample {
    fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| InputState::new(w, cx).placeholder("Search"));
        let heard = cx.subscribe_in(&field, w, |me: &mut Self, field, e: &InputEvent, _, cx| {
            let text = field.read(cx).value();
            me.told.push(format!("{e:?} {text}"));
            cx.notify();
        });
        Self {
            clicks: 0,
            field,
            told: Vec::new(),
            keys: Vec::new(),
            focus: cx.focus_handle(),
            rows: UniformListScrollHandle::new(),
            open: false,
            above: false,
            _heard: heard,
        }
    }
}

impl Render for Sample {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity();
        div()
            .id("root")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|me, e: &KeyDownEvent, _, cx| {
                me.keys.push(e.keystroke.key.clone());
                cx.notify();
            }))
            .size_full()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(10.))
            .bg(rgb(0xffffff))
            .text_color(rgb(0x202020))
            .child(
                div()
                    .id("button")
                    .w(px(120.))
                    .h(px(30.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .bg(rgb(0x2468d6))
                    .hover(|s| s.bg(rgb(0x1040a0)))
                    .text_color(rgb(0xffffff))
                    .on_click(cx.listener(|me, _: &ClickEvent, _, cx| {
                        me.clicks += 1;
                        cx.notify();
                    }))
                    .child(format!("Clicked {}", self.clicks)),
            )
            .child(Input::new(&self.field))
            .when(self.open, |d| d.child(div().absolute().inset_0().occlude().bg(rgb(0x000000))))
            .child(
                div()
                    .when(self.above, |d| {
                        let note = div().w(px(80.)).h(px(20.)).bg(rgb(0xff0000)).child("A note");
                        d.child(deferred(
                            anchored().anchor(Anchor::BottomLeft).offset(point(px(30.), px(-5.))).child(note),
                        ))
                    })
                    .child(
                        uniform_list("rows", 100, move |range, _, cx| {
                            let me = me.read(cx);
                            range
                                .map(|i| div().h(px(20.)).w_full().child(format!("Row {i} of {}", me.clicks)))
                                .collect::<Vec<_>>()
                        })
                        .track_scroll(&self.rows)
                        .h(px(200.)),
                    ),
            )
    }
}

fn start() -> (Stage, WindowId, Entity<Sample>) {
    let s = Stage::new(NoFiles).unwrap();
    let options = WindowOptions {
        title: "Sample".into(),
        bounds: WindowBounds::Windowed(Bounds { origin: point(px(0.), px(0.)), size: size(px(400.), px(300.)) }),
        least: None,
        resizable: true,
    };
    let (id, view) = s.update(|cx| {
        let mut view = None;
        let id = cx.open_window(options, |w, cx| view.insert(cx.new(|cx| Sample::new(w, cx))).clone()).unwrap();
        (id, view.unwrap())
    });
    s.resize([400., 300.], 1.);
    s.wait(Duration::from_millis(50));
    (s, id, view)
}

fn pixel(s: &Stage, x: u32, y: u32) -> [u8; 4] {
    let (w, _, all) = s.picture();
    let i = ((y * w + x) * 4) as usize;
    all[i..i + 4].try_into().unwrap()
}

#[test]
fn buttons_and_rows() {
    let (s, id, view) = start();
    assert_eq!(pixel(&s, 300, 25), [255, 255, 255, 255]);
    assert_eq!(pixel(&s, 20, 25), [0x24, 0x68, 0xd6, 255]);
    s.move_mouse([20., 25.]);
    assert_eq!(pixel(&s, 20, 25), [0x10, 0x40, 0xa0, 255]);
    s.click([20., 25.], MouseButton::Left);
    s.click([20., 25.], MouseButton::Left);
    s.click([200., 25.], MouseButton::Left);
    assert_eq!(view.update(&mut Me(&s), |v, _| v.clicks), 2);
    let texts = |s: &Stage| s.texts(id).into_iter().map(|t| t.text).collect::<Vec<_>>();
    let all = texts(&s);
    assert!(all.contains(&"Clicked 2".to_owned()) && all.contains(&"Row 0 of 2".to_owned()), "{all:?}");
    assert!(!all.iter().any(|t| t.starts_with("Row 20 ")), "{all:?}");
    s.turn_wheel([100., 200.], -400.);
    s.wait(Duration::from_millis(50));
    let all = texts(&s);
    assert!(all.contains(&"Row 20 of 2".to_owned()) && !all.contains(&"Row 0 of 2".to_owned()), "{all:?}");
}

struct Me<'a>(&'a Stage);
impl AppContext for Me<'_> {
    fn with_app<R>(&mut self, f: impl FnOnce(&mut axiokyn_view::App) -> R) -> Option<R> {
        Some(self.0.update(f))
    }
}

#[test]
fn a_field_and_the_keys() {
    let (s, id, view) = start();
    let placeholder = s.texts(id).iter().any(|t| t.text == "Search");
    assert!(placeholder);
    // The keys go to whoever is there when nobody has them.
    s.press_keys("ctrl-k");
    s.click([100., 62.], MouseButton::Left);
    s.type_text("héllo");
    s.press_keys("enter");
    s.press_keys("ctrl-enter");
    s.press_keys("backspace");
    s.wait(Duration::from_millis(32));
    let (told, keys) = view.update(&mut Me(&s), |v, _| (v.told.clone(), v.keys.clone()));
    let want = [
        "Focus ",
        "Change h",
        "Change hé",
        "Change hél",
        "Change héll",
        "Change héllo",
        "PressEnter { secondary: false, shift: false } héllo",
        "PressEnter { secondary: true, shift: false } héllo",
        "Change héll",
    ];
    assert_eq!(told, want);
    assert_eq!(keys, ["k", "h", "é", "l", "l", "o", "enter", "enter"]);
    assert!(!s.texts(id).iter().any(|t| t.text == "Search"));
    // Something else takes the keys.
    s.update_window(id, |w, cx| {
        let f = view.read(cx).focus.clone();
        w.focus(&f, cx);
    });
    s.wait(Duration::from_millis(32));
    assert_eq!(view.update(&mut Me(&s), |v, _| v.told.last().cloned()).as_deref(), Some("Blur héll"));
}

#[test]
fn what_is_on_top_takes_the_mouse() {
    let (s, _, view) = start();
    view.update(&mut Me(&s), |v, cx| {
        v.open = true;
        cx.notify();
    });
    s.draw();
    assert_eq!(pixel(&s, 20, 25), [0, 0, 0, 255]);
    s.click([20., 25.], MouseButton::Left);
    assert_eq!(view.update(&mut Me(&s), |v, _| v.clicks), 0);
}

#[test]
fn a_note_over_its_place_moves_nothing() {
    let (s, id, view) = start();
    let place = |what: &str| s.texts(id).into_iter().find(|t| t.text == what).map(|t| t.place);
    let row = place("Row 0 of 0").unwrap();
    view.update(&mut Me(&s), |v, cx| {
        v.above = true;
        cx.notify();
    });
    s.draw();
    assert_eq!(place("Row 0 of 0").unwrap(), row);
    // Its corner below at the left goes 5 over the place that it would have had: where the rows start.
    let [x, top] = [117, row[1].round() as u32 - 5];
    assert_eq!(pixel(&s, x, top - 1), [255, 0, 0, 255]);
    assert_eq!(pixel(&s, x, top - 20), [255, 0, 0, 255]);
    assert_ne!(pixel(&s, x, top), [255, 0, 0, 255]);
    assert_ne!(pixel(&s, x, top - 21), [255, 0, 0, 255]);
}

/// A word after that part of the window.
struct Word(f32);
impl Render for Word {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let around = div().size_full().flex().items_center().bg(rgb(0xffffff));
        let around = around.child(div().flex_none().w(relative(self.0)));
        around.text_size(px(26.)).text_color(rgb(0x000000)).child("Aa")
    }
}

#[test]
fn a_word_is_whole_wherever_it_is() {
    let s = Stage::new(NoFiles).unwrap();
    let options = WindowOptions {
        title: "Word".into(),
        bounds: WindowBounds::Windowed(Bounds { origin: point(px(0.), px(0.)), size: size(px(100.), px(60.)) }),
        least: None,
        resizable: true,
    };
    let mut word = None;
    s.update(|cx| cx.open_window(options, |_, cx| word.insert(cx.new(|_| Word(0.))).clone()).unwrap());
    for scale in [1., 1.25, 1.45, 2.9] {
        s.resize([700., 60.], scale);
        // In the middle of two pixels, or almost.
        let ink = |far: f32| {
            word.as_ref().unwrap().update(&mut Me(&s), |w, cx| {
                w.0 = far / (700. * scale);
                cx.notify();
            });
            s.draw();
            s.picture().2.chunks(4).map(|p| 255 - p[0] as u64).sum::<u64>()
        };
        let all: Vec<u64> = (0..60).map(|i| ink(500.5 + i as f32)).collect();
        let (least, most) = (all.iter().min().unwrap(), all.iter().max().unwrap());
        assert!(*least * 10 > *most * 9, "{least} to {most} at {scale}");
    }
}

/// Two fields and a slider, with or without a dialog over them.
struct Form {
    fields: [Entity<InputState>; 3],
    slider: Entity<SliderState>,
    dialog: bool,
}
impl Render for Form {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let [one, two, over] = &self.fields;
        let all = div().relative().size_full().flex().flex_col().gap(px(10.)).p(px(10.)).bg(rgb(0xffffff));
        all.child(Input::new(one)).child(Slider::new(&self.slider)).child(Input::new(two)).when(self.dialog, |d| {
            let own = div().size_full().occlude().bg(rgb(0xeeeeee)).p(px(20.)).child(Input::new(over));
            d.child(deferred(div().absolute().inset_0().child(own)))
        })
    }
}

#[test]
fn tab_goes_from_one_to_the_next() {
    let s = Stage::new(NoFiles).unwrap();
    let options = WindowOptions {
        title: "Form".into(),
        bounds: WindowBounds::Windowed(Bounds { origin: point(px(0.), px(0.)), size: size(px(300.), px(200.)) }),
        least: None,
        resizable: true,
    };
    let mut form = None;
    s.update(|cx| {
        cx.open_window(options, |w, cx| {
            let fields = [0; 3].map(|_| cx.new(|cx| InputState::new(w, cx)));
            let slider = cx.new(|_| SliderState::new().max(10.).default_value(5.));
            form.insert(cx.new(|_| Form { fields, slider, dialog: false })).clone()
        })
        .unwrap()
    });
    let form = form.unwrap();
    s.resize([300., 200.], 1.);
    s.draw();
    let all = || {
        s.draw();
        s.update(|cx| {
            let f = form.read(cx);
            (f.fields.clone().map(|f| f.read(cx).value().to_string()), f.slider.read(cx).value().start())
        })
    };
    let press = |k: &str| assert!(s.press_keys(k), "{k}");
    press("tab");
    s.draw();
    s.type_text("a");
    press("tab");
    s.draw();
    press("right");
    press("up");
    press("pagedown");
    press("right");
    press("tab");
    s.draw();
    s.type_text("b");
    assert_eq!(all(), (["a".into(), "b".into(), "".into()], 1.));
    // Around, and back.
    press("tab");
    s.draw();
    s.type_text("c");
    press("shift-tab");
    s.draw();
    s.type_text("d");
    assert_eq!(all().0[1].len(), 2, "{:?}", all());
    // What is under a dialog is not a stop.
    form.update(&mut Me(&s), |f, cx| {
        f.dialog = true;
        cx.notify();
    });
    s.draw();
    for _ in 0..3 {
        press("tab");
        s.draw();
    }
    s.type_text("e");
    let (texts, _) = all();
    assert_eq!((texts[0].len(), texts[1].len(), texts[2].as_str()), (2, 2, "e"));
}

struct Layers {
    /// What each press got to.
    told: Vec<&'static str>,
    open: bool,
    focus: FocusHandle,
    field: Entity<InputState>,
}

impl Render for Layers {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tell = |what| {
            cx.listener(move |me: &mut Self, _: &MouseDownEvent, _, cx| {
                me.told.push(what);
                cx.notify();
            })
        };
        let row = div()
            .id("row")
            .track_focus(&self.focus)
            .h(px(40.))
            .on_mouse_down(MouseButton::Left, tell("row"))
            .on_click(cx.listener(|me, _: &ClickEvent, _, _| me.told.push("click")));
        let over = div()
            .id("over")
            .absolute()
            .inset_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|me, _: &MouseDownEvent, _, cx| {
                    me.open = false;
                    cx.notify();
                    cx.stop_propagation();
                }),
            )
            .on_mouse_down(MouseButton::Right, tell("right"));
        // a panel that keeps its presses for itself still has a field to write in
        let panel = div()
            .id("panel")
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(Input::new(&self.field));
        let root = div().id("root").size_full().on_mouse_down(MouseButton::Left, tell("root"));
        root.child(row).child(panel).when(self.open, |d| d.child(over))
    }
}

#[test]
fn a_press_that_was_stopped_goes_no_further() {
    let s = Stage::new(NoFiles).unwrap();
    let options = WindowOptions {
        title: "Layers".into(),
        bounds: WindowBounds::Windowed(Bounds { origin: point(px(0.), px(0.)), size: size(px(300.), px(200.)) }),
        least: None,
        resizable: true,
    };
    let mut page = None;
    let id = s
        .update(|cx| {
            cx.open_window(options, |w, cx| {
                let (field, focus) = (cx.new(|cx| InputState::new(w, cx)), cx.focus_handle());
                page.insert(cx.new(|_| Layers { told: Vec::new(), open: true, focus, field })).clone()
            })
        })
        .unwrap();
    let page = page.unwrap();
    s.resize([300., 200.], 1.);
    s.draw();
    let state = || {
        s.update_window(id, |w, cx| {
            let page = page.read(cx);
            (page.told.clone(), page.open, page.focus.is_focused(w))
        })
        .unwrap()
    };
    // The one that closes what was open does nothing to what is under it.
    s.click([20., 20.], MouseButton::Left);
    s.draw();
    assert_eq!(state(), (vec![], false, false));
    s.click([20., 20.], MouseButton::Left);
    s.draw();
    assert_eq!(state(), (vec!["row", "root", "click"], false, true));
    s.click([100., 55.], MouseButton::Left);
    s.draw();
    s.type_text("a");
    assert_eq!(state().0.len(), 3);
    assert_eq!(s.update(|cx| page.read(cx).field.read(cx).value().to_string()), "a");
}
