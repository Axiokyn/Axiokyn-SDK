// SPDX-License-Identifier: GPL-3.0-or-later
//! Small designs, compiled and run by the engine without a screen: that the
//! compiler understands them and that they end up where they have to.

use axiokyn_gui::api::Part;
use axiokyn_gui::platform::{MouseButton, WindowEvent};
use axiokyn_gui::{AnyRows, LogicalPosition, RowList, SharedText, Slot, Window, api, graph, tree, unit};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};

/// A folder of its own, gone with it.
struct Folder(PathBuf);

impl Folder {
    fn new(design: &str, po: &str) -> Folder {
        static NUMBER: AtomicU32 = AtomicU32::new(0);
        let n = NUMBER.fetch_add(1, Ordering::Relaxed);
        let f = std::env::temp_dir().join(format!("axiokyn-design-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&f).unwrap();
        std::fs::write(f.join("main.ui"), design).unwrap();
        std::fs::write(f.join("es.po"), po).unwrap();
        Folder(f)
    }
    fn compile(&self) -> Result<axiokyn_gui_build::encode::Encoded, String> {
        self.compile_with(std::slice::from_ref(&self.0), None)
    }
    /// With the folder `kit` inside it as the library `@kit`.
    fn compile_with(&self, i18n: &[PathBuf], also: Option<&str>) -> Result<axiokyn_gui_build::encode::Encoded, String> {
        let sources = axiokyn_gui_build::Sources {
            main: self.0.join("main.ui"),
            i18n: i18n.to_vec(),
            libraries: vec![("kit".into(), self.0.join("kit"))],
            also: also.map(|f| self.0.join(f)),
            ..Default::default()
        };
        axiokyn_gui_build::compile(&sources).map(|x| x.0)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A window of a design. Each test has a thread, and the interface is one
/// for each thread.
struct Shown {
    window: Rc<Window>,
    root: Part,
    api: String,
}

/// Shows `export component Main is Window { … }` 400 x 300.
fn show(design: &str) -> Shown {
    show_with(design, "")
}

fn show_with(design: &str, po: &str) -> Shown {
    run(Folder::new(design, po).compile())
}

fn run(done: Result<axiokyn_gui_build::encode::Encoded, String>) -> Shown {
    let done = done.unwrap_or_else(|e| panic!("{e}"));
    let bytes: Vec<u8> = done.words.iter().flat_map(|w| w.to_le_bytes()).collect();
    unit::load(bytes.leak(), &[]);
    let window = Window::new(0);
    window.resize([400, 300], 1.0);
    window.set_awake(true);
    let s = Shown { root: api::root(&window), window, api: done.api };
    s.settle();
    s
}

impl Shown {
    fn settle(&self) {
        tree::settle();
        tree::run_changes();
        self.window.prepare();
    }

    /// Where the app finds something of the window.
    fn slot(&self, what: &str) -> u32 {
        let start = self.api.find(&format!("fn {what}(")).unwrap_or_else(|| panic!("no {what} in {}", self.api));
        let rest = &self.api[start..];
        let call = rest.find("self.0.").expect("it asks for its slot");
        let rest = &rest[call..];
        let digits = &rest[rest.find('(').unwrap() + 1..];
        digits[..digits.find(|c: char| !c.is_ascii_digit()).unwrap()].parse().unwrap()
    }
    fn get<T: Slot>(&self, name: &str) -> T {
        self.root.get(self.slot(&format!("get_{name}")))
    }
    fn set<T: Slot>(&self, name: &str, value: T) {
        self.root.set(self.slot(&format!("set_{name}")), value);
        self.settle();
    }
    fn num(&self, name: &str) -> f32 {
        self.get(name)
    }
    fn text(&self, name: &str) -> String {
        self.get::<SharedText>(name).to_string()
    }
    fn click(&self, x: f32, y: f32) {
        let position = LogicalPosition::new(x, y);
        let button = MouseButton::Left;
        self.window.tell_event(WindowEvent::MouseMoved { position });
        self.window.tell_event(WindowEvent::MousePressed { position, button });
        self.window.tell_event(WindowEvent::MouseReleased { position, button });
        self.settle();
    }
    fn later(&self, ms: u64) {
        graph::advance(graph::now() + ms * 1_000_000);
        graph::tick();
        self.settle();
    }
}

fn window(inside: &str) -> String {
    format!("export component Main is Window {{ background: white; {inside} }}")
}

/// What it says of a design that is wrong.
fn mistake(design: &str) -> String {
    let f = Folder::new(design, "");
    let e = f.compile().err().unwrap_or_else(|| panic!("nothing wrong with {design}"));
    let file = format!("{}:", f.0.join("main.ui").display());
    e.strip_prefix(&file).unwrap_or_else(|| panic!("where is it? {e}")).to_string()
}

#[test]
fn sizes_and_places_nobody_says() {
    let s = show(&window(
        "a := Box { b := Box { width: 50%; height: 20px; } }
         c := Box { x: 7px; width: 10px; height: 100%; }
         shown <length> aw: a.width; shown <length> ah: a.height;
         shown <length> bw: b.width; shown <length> bx: b.x; shown <length> by: b.y;
         shown <length> cx: c.x; shown <length> cy: c.y; shown <length> ch: c.height;",
    ));
    // All of it; and in the middle, if it is smaller.
    assert_eq!([s.num("aw"), s.num("ah")], [400.0, 300.0]);
    assert_eq!([s.num("bw"), s.num("bx"), s.num("by")], [200.0, 100.0, 140.0]);
    assert_eq!([s.num("cx"), s.num("cy"), s.num("ch")], [7.0, 0.0, 300.0]);
    s.window.resize([200, 100], 1.0);
    s.settle();
    assert_eq!([s.num("bw"), s.num("bx"), s.num("by")], [100.0, 50.0, 40.0]);
}

#[test]
fn a_row_shares_what_is_left() {
    let s = show(&window(
        "given <bool> more;
         Across {
             padding: 10px; padding-left: 20px; spacing: 5px;
             a := Box { width: 50px; }
             if root.more: Box { width: 45px; }
             b := Box { grow-across: 1; }
             c := Box { grow-across: 3; min-width: 20px; max-height: 40px; }
         }
         shown <length> ax: a.x; shown <length> aw: a.width; shown <length> ah: a.height;
         shown <length> bx: b.x; shown <length> bw: b.width;
         shown <length> cw: c.width; shown <length> ch: c.height; shown <length> cy: c.y;",
    ));
    assert_eq!([s.num("ax"), s.num("aw"), s.num("ah")], [20.0, 50.0, 280.0]);
    // 400 less 30 of padding, 10 between them, the first one and the 20 the
    // last one always has: 290, one part of four and three.
    assert_eq!([s.num("bx"), s.num("bw"), s.num("cw")], [75.0, 72.5, 237.5]);
    assert_eq!([s.num("ch"), s.num("cy")], [40.0, 10.0]);
    s.set("more", true);
    assert_eq!([s.num("bx"), s.num("bw"), s.num("cw")], [125.0, 60.0, 200.0]);
}

#[test]
fn a_row_with_something_that_is_never_there() {
    // `mark` is not given by anyone, so the compiler knows it is not there;
    // the row counts it all the same.
    let design = "component Head is Across {
             given <bool> mark: false;
             spacing: 5px;
             if root.mark: Box { width: 45px; }
             a := Box { width: 50px; }
             b := Box { grow-across: 1; }
             shown <length> bx: b.x; shown <length> bw: b.width;
         }";
    let s = show(&format!(
        "{design} {}",
        window("h := Head { } shown <length> bx: h.bx; shown <length> bw: h.bw; shown <length> asks: h.min-width;")
    ));
    assert_eq!([s.num("bx"), s.num("bw")], [55.0, 345.0]);
}

#[test]
fn a_component_is_as_big_as_what_is_inside() {
    let s = show(
        "component Card is Box {
             given <length> gap: 4px;
             Down { padding: root.gap; spacing: root.gap; @inside }
         }
         export component Main is Window {
             background: white;
             Down {
                 align: start;
                 a := Card { Box { height: 10px; } Box { height: 20px; } }
                 b := Card { gap: 1px; Box { height: 10px; } }
             }
             shown <length> ah: a.height; shown <length> by: b.y; shown <length> bh: b.height;
         }",
    );
    assert_eq!([s.num("ah"), s.num("by"), s.num("bh")], [42.0, 42.0, 12.0]);
}

#[test]
fn the_same_worked_out_before_and_while_running() {
    // Each one with a number the compiler knows and with one only known later.
    let list = [
        ("float", "V * 2 + 1 / 4"),
        ("float", "-V - 2.5"),
        ("float", "max(V, 2, 9) - min(V, -1)"),
        ("float", "clamp(V, 0, 1) + abs(-V)"),
        ("float", "mod(V * 7, 4) + pow(V, 2)"),
        ("float", "round(V / 2) + floor(V / 2) + ceil(V / 2)"),
        ("int", "V / 2"),
        ("int", "round(V * 1.4)"),
        ("float", "V > 2 && !(V >= 4) ? 10 : 20"),
        ("float", "V == 3 || V < 1 ? 1 : V != 2 ? 5 : 6"),
        ("length", "V * 1px + 3px"),
        ("float", "(V * 9px) / 2px"),
        ("float", "0.1 + V * 0.2"),
    ];
    let mut inside = String::from("given <float> seen: 3;");
    for (i, (ty, e)) in list.iter().enumerate() {
        inside += &format!("shown <{ty}> a{i}: {};", e.replace('V', "3"));
        inside += &format!("shown <{ty}> b{i}: {};", e.replace('V', "root.seen"));
    }
    inside += r#"shown <string> ta: "n" + 3 + "/" + 1.5; shown <string> tb: "n" + root.seen + "/" + 1.5;"#;
    let s = show(&window(&inside));
    for (i, (ty, e)) in list.iter().enumerate() {
        let get = |n: &str| if *ty == "int" { s.get::<i32>(n) as f32 } else { s.num(n) };
        assert_eq!(get(&format!("a{i}")), get(&format!("b{i}")), "{e}");
    }
    assert_eq!([s.num("a0"), s.num("a1"), s.num("a8")], [6.25, -5.5, 10.0]);
    assert_eq!([s.text("ta"), s.text("tb")], ["n3/1.5", "n3/1.5"]);
}

#[test]
fn a_list_only_has_the_rows_in_sight() {
    let s = show(
        "component LongList is Mover {}
         export component Main is Window {
             background: white;
             given <[string]> rows;
             shared <int> made; shared <int> clicked: -1;
             list := LongList {
                 for r[i] in root.rows: Touch {
                     height: 30px;
                     init => { root.made += 1; }
                     clicked => { root.clicked = i; }
                 }
             }
             shown <length> tall: list.content-height;
             public function go(y: length) { list.content-y = y; }
             shown <length> down: list.content-y;
         }",
    );
    let rows: Vec<SharedText> = (0..10_000).map(|i| i.to_string().into()).collect();
    s.set("rows", AnyRows::new(RowList::from(rows)));
    assert_eq!(s.num("tall"), 300_000.0);
    assert!(s.get::<i32>("made") <= 12, "{} rows for 300 px", s.get::<i32>("made"));
    s.click(10.0, 65.0);
    assert_eq!(s.get::<i32>("clicked"), 2);
    let at = s.api.find("self.0.run(").unwrap() + "self.0.run(".len();
    let mut numbers = s.api[at..].split(',').map(|n| n.trim().parse::<u32>().unwrap_or(0));
    let (inst, code) = (numbers.next().unwrap(), numbers.next().unwrap());
    s.root.run::<()>(inst, code, &[(-150_000.0f32).into_value()]);
    s.settle();
    s.click(10.0, 65.0);
    assert_eq!((s.get::<i32>("clicked"), s.num("down")), (5002, -150_000.0));
    assert!(s.get::<i32>("made") <= 24);
}

#[test]
fn a_component_gives_what_is_inside_to_another() {
    // The frame gives its own to a card, two components in; the window gives
    // its own to the frame it is made of; what is given sees who wrote it.
    let s = show(
        "component Card is Box { Down { padding: 4px; @inside } }
         component Frame is Window {
             background: white;
             given <length> top: 10px;
             Card { y: root.top; height: 50px; Box { @inside } }
         }
         component Page is Frame { shown <int> mine: 1; Box { x: 3px; @inside } }
         export component Main is Page {
             given <length> wide: 20px;
             a := Box { x: 2px; width: root.wide; height: 5px; }
             if root.wide > 0px: Box { init => { root.seen = root.wide; } }
             shown <length> ax: a.window-position.x; shown <length> ay: a.window-position.y;
             shown <length> aw: a.width; shared <length> seen;
         }",
    );
    assert_eq!([s.num("ax"), s.num("aw"), s.num("seen")], [9.0, 20.0, 20.0]);
    assert!(s.num("ay") >= 14.0, "{}", s.num("ay"));
    // In a `for`, there would be more than one of each.
    let e = mistake(
        "component Card is Box { @inside }
         component Many is Box { for i in 2: Card { @inside } }
         export component Main is Window { background: white; Many { Box { } } }",
    );
    assert!(e.contains("@inside cannot be inside a `for`"), "{e}");
}

#[test]
fn a_list_given_its_rows() {
    let s = show(
        "component LongList is Mover {}
         component Pane is Box { shown <length> tall: list.content-height; list := LongList { @inside } Box { width: 4px; } }
         component Whole is Box { shown <length> tall: pane.tall; pane := Pane { @inside } }
         export component Main is Window {
             background: white;
             shared <int> made; shared <int> clicked: -1;
             whole := Whole {
                 for i in 10000: Touch {
                     height: 30px;
                     init => { root.made += 1; }
                     clicked => { root.clicked = i; }
                 }
             }
             shown <length> tall: whole.tall;
         }",
    );
    assert_eq!(s.num("tall"), 300_000.0);
    assert!(s.get::<i32>("made") <= 12, "{} rows for 300 px", s.get::<i32>("made"));
    s.click(10.0, 65.0);
    assert_eq!(s.get::<i32>("clicked"), 2);
}

#[test]
fn two_properties_that_are_one() {
    let s = show(
        "component Switch is Touch {
             shared <bool> on;
             clicked => { root.on = !root.on; }
         }
         export component Main is Window {
             background: white;
             shared <bool> lit: true; shared <int> times;
             changed lit => { root.times += 1; }
             Switch { on <-> root.lit; }
         }",
    );
    assert!(s.get::<bool>("lit"));
    s.click(5.0, 5.0);
    assert_eq!((s.get::<bool>("lit"), s.get::<i32>("times")), (false, 1));
    s.set("lit", true);
    s.click(5.0, 5.0);
    assert_eq!((s.get::<bool>("lit"), s.get::<i32>("times")), (false, 3));
}

#[test]
fn what_is_outside_wins_and_each_one_has_its_own() {
    let s = show(
        "component Base is Box { given <int> n: 1; shown <int> twice: root.n * 2; }
         component Middle is Base { n: 5; }
         export component Main is Window {
             background: white;
             given <int> given: 9;
             a := Base {} b := Middle {} c := Middle { n: 7; } d := Middle { n: root.given; }
             shown <string> all: a.twice + \" \" + b.twice + \" \" + c.twice + \" \" + d.twice;
         }",
    );
    assert_eq!(s.text("all"), "2 10 14 18");
    s.set("given", 4);
    assert_eq!(s.text("all"), "2 10 14 8");
}

#[test]
fn a_popup_opens_and_closes() {
    let s = show(&window(
        "shared <int> picked;
         menu := Popup {
             x: 20px; y: 100px; width: 80px; height: 40px;
             Touch { clicked => { root.picked += 1; menu.close(); } }
         }
         Touch { height: 50px; y: 0px; clicked => { menu.show(); } }
         shown <bool> open: menu.is-shown;",
    ));
    assert!(!s.get::<bool>("open"));
    s.click(30.0, 110.0);
    assert_eq!((s.get::<i32>("picked"), s.get::<bool>("open")), (0, false));
    s.click(30.0, 10.0);
    assert!(s.get::<bool>("open"));
    s.click(30.0, 110.0);
    assert_eq!((s.get::<i32>("picked"), s.get::<bool>("open")), (1, false));
}

#[test]
fn what_a_screen_reader_is_told() {
    use axiokyn_gui::reader::{Ask, Role, Seen, WINDOW};
    let w = show(
        r#"export component Main is Window {
            own <bool> list;
            shared <bool> on;
            shared <float> amount: 0.25;
            shared <string> written: "Hola";
            shared <int> at: 1;
            background: white;
            title: self.list ? "" : "A window";
            Text { color: black; text: "Loose"; y: 0px; height: 20px; }
            Box {
                reader-role: group; reader-name: "Volume"; reader-about: "Of it all"; y: 20px; height: 40px;
                Box {
                    reader-role: slider; reader-now: root.amount; reader-most: 2; reader-step: 0.1;
                    reader-move-to(v) => { root.amount = v; }
                    width: 100px;
                    Text { color: black; text: "a quarter"; }
                }
                if !root.on: Box {
                    reader-role: switch; reader-checked: root.on; x: 200px; width: 50px;
                    reader-press => { root.on = true; }
                }
            }
            Input { color: black; selected-background: black; selected-color: white; reader-name: "Who"; y: 60px; height: 20px; text <-> root.written; }
            Box { reader-role: none; Text { color: black; text: "Not for it"; } }
            Box { visible: root.on; Text { color: black; text: "Not for it yet"; } }
            Mover {
                y: 200px; height: 50px; content-height: 200px;
                Text { color: black; text: "In sight"; y: 0px; }
                Text { color: black; text: "Further down"; y: 100px; }
            }
            keys := Keys {
                y: 100px; height: 60px;
                init => { self.focus(); }
                Box {
                    reader-role: list;
                    for t[i] in ["one", "two"]: Box {
                        reader-role: row; reader-current: root.at == i; reader-selected: root.at == i;
                        y: i * 20px; height: 20px;
                        Text { color: black; text: t; }
                        Box { reader-role: button; reader-name: "Play"; x: 50px; }
                    }
                }
            }
        }"#,
    );
    w.settle();
    let seen = Seen::new(&w.window);
    let find = |s: &Seen, name: &str, role: Role| {
        let of = |n: &axiokyn_gui::reader::Node| n.name == name && n.role == role;
        s.nodes.iter().find(|(_, n)| of(n)).map(|(id, n)| (*id, n.clone())).unwrap_or_else(|| panic!("no {name}"))
    };
    let all = &seen.nodes[&WINDOW];
    assert_eq!((all.name.as_str(), all.children.len()), ("A window", 6));
    assert_eq!(find(&seen, "Loose", Role::Text).1.place[1], 0);
    // What scrolls is told whole.
    assert!(!find(&seen, "In sight", Role::Text).1.outside && find(&seen, "Further down", Role::Text).1.outside);
    // They are called as the group; the text of an amount is its value.
    let (slider, n) = find(&seen, "Volume", Role::Slider);
    assert_eq!((n.value.as_str(), n.about.as_str(), n.place), ("a quarter", "Of it all", [150, 20, 100, 40]));
    assert_eq!(n.range.map(|r| (r.now, r.most)), Some((0.25, 2.0)));
    let (switch, n) = find(&seen, "Volume", Role::Switch);
    assert_eq!((n.checked, n.pressable, n.movable), (Some(false), true, false));
    let (field, n) = find(&seen, "Who", Role::Field);
    assert_eq!(n.writing.unwrap().text, "Hola");
    assert!(!seen.nodes.values().any(|n| n.name.contains("Not for it")));
    // The keyboard is in the row of the list it is at, which has a button.
    let (row, n) = find(&seen, "two", Role::Row);
    assert_eq!((seen.focus, n.children.len(), n.selected), (row, 1, Some(true)));

    seen.act(&w.window, slider, Ask::Move(1.5));
    seen.act(&w.window, field, Ask::Write("Chau".into()));
    seen.act(&w.window, field, Ask::Select(1, 3));
    seen.act(&w.window, field, Ask::Focus);
    seen.act(&w.window, switch, Ask::Press);
    // What is not there any more hears nothing.
    seen.act(&w.window, switch, Ask::Press);
    w.settle();
    assert_eq!((w.num("amount"), w.text("written"), w.get::<bool>("on")), (1.5, "Chau".to_owned(), true));
    let seen = Seen::new(&w.window);
    assert_eq!(seen.focus, field);
    assert_eq!(seen.nodes[&field].writing.as_ref().unwrap().selected, [1, 3]);
    assert!(!seen.nodes.contains_key(&switch));
}

#[test]
fn a_text_of_many_lines() {
    let s = show(
        r#"export component Main is Window {
            background: white;
            shared <string> written;
            shown <length> tall: field.wanted-height;
            shown <length> down: -pane.content-y;
            pane := Mover {
                x: 0px; y: 0px; width: 120px; height: 60px;
                content-height: max(self.height, field.wanted-height);
                field := Input {
                    color: black; selected-background: black; selected-color: white; font-size: 12px;
                    x: 0px; y: 0px; width: 120px; height: pane.content-height;
                    one-line: false; wrap: words; text <-> root.written;
                    init => { self.focus(); }
                }
            }
        }"#,
    );
    let key = |c: char| {
        s.window.tell_event(WindowEvent::KeyPressed { text: c.to_string().into() });
        s.window.tell_event(WindowEvent::KeyReleased { text: c.to_string().into() });
        s.settle();
    };
    use axiokyn_gui::input::key;
    let line = s.num("tall");
    assert!(line > 10.0);
    "one".chars().for_each(key);
    key(key::RETURN);
    "two".chars().for_each(key);
    assert_eq!((s.text("written").as_str(), s.num("tall")), ("one\ntwo", 2.0 * line));
    // Up keeps its place in the line.
    key(key::UP);
    key('!');
    assert_eq!(s.text("written"), "one!\ntwo");
    // What does not fit goes on under it.
    s.set("written", SharedText::from("a word and another word and one more"));
    assert!(s.num("tall") >= 2.0 * line, "{}", s.num("tall"));
    // The caret is always in sight, a page at a time too.
    let many = (0..20).map(|i| i.to_string()).collect::<Vec<_>>().join("\n");
    s.set("written", SharedText::from(many.as_str()));
    key(key::PAGE_UP);
    (0..9).for_each(|_| key(key::PAGE_UP));
    assert_eq!(s.num("down"), 0.0);
    key(key::HOME);
    key('>');
    assert!(s.text("written").starts_with(">0\n1\n"));
    key(key::PAGE_DOWN);
    key(key::PAGE_DOWN);
    let one = s.num("down");
    assert!(one > 0.0 && one <= 60.0, "{one}");
    (0..19).for_each(|_| key(key::PAGE_DOWN));
    key(key::END);
    key('<');
    assert!(s.text("written").ends_with("\n19<"));
    assert!((s.num("down") - (s.num("tall") - 60.0)).abs() < 0.1);
}

#[test]
fn what_is_chosen_and_a_line_in_pieces() {
    let s = show(
        r#"export component Main is Window {
            background: white;
            shown <string> chosen: field.chosen-text;
            field := Input {
                color: black; selected-background: black; selected-color: white; font-size: 12px;
                x: 0px; y: 0px; width: 60px; height: 20px; text: "one two";
                init => { self.focus(); }
            }
            Path {
                x: 0px; y: 20px; width: 60px; height: 20px; view-width: 60; view-height: 20;
                stroke: black; stroke-width: 4px; stroke-dash: 10px; stroke-gap: 5px;
                drawing: "M 0 10 H 60";
            }
        }"#,
    );
    assert_eq!(s.text("chosen"), "");
    let tell = |event| s.window.tell_event(event);
    use axiokyn_gui::input::key;
    let word = |c: char| c.to_string().into();
    tell(WindowEvent::KeyPressed { text: word(key::END) });
    tell(WindowEvent::KeyPressed { text: word(key::SHIFT) });
    (0..3).for_each(|_| tell(WindowEvent::KeyPressed { text: word(key::LEFT) }));
    tell(WindowEvent::KeyReleased { text: word(key::SHIFT) });
    s.settle();
    assert_eq!(s.text("chosen"), "two");
    // The middle of the line, that leaves room for its own width: ten with it
    // and five without.
    let mut region = axiokyn_gui::draw::Region::default();
    region.add(axiokyn_gui::draw::Rect { x0: 0, y0: 0, x1: 400, y1: 300 });
    let mut out = vec![0u32; 400 * 300];
    s.window.paint(&mut out, 400, &region);
    let row = &out[30 * 400..][..61];
    let dark: Vec<bool> = row.iter().map(|p| p >> 24 > 0x80).collect();
    assert_eq!(dark, (0..61).map(|x| (6..54).contains(&x) && (x - 6) % 15 < 10).collect::<Vec<_>>());
}

#[test]
fn what_is_animated_gets_there_little_by_little() {
    let s = show(&window(
        "given <bool> far;
         shown <length> way: far ? 100px : 0px;
         animate way { duration: 200ms; }",
    ));
    s.later(1000);
    assert_eq!(s.num("way"), 0.0);
    s.set("far", true);
    s.num("way");
    s.later(100);
    let half = s.num("way");
    assert!(half > 1.0 && half < 99.0, "{half}");
    s.later(150);
    assert_eq!(s.num("way"), 100.0);
}

#[test]
fn texts_in_another_language() {
    let po = "msgctxt \"Main\"\nmsgid \"{0} of {1}\"\nmsgstr \"de {1}, {0}\"\n\nmsgctxt \"Other\"\nmsgid \"Yes\"\nmsgstr \"Sí\"\n";
    let s = show_with(
        &window(
            "given <int> n: 3;
             shown <string> a: @say(\"{0} of {1}\", root.n, 8); shown <string> b: @say(\"Other\" => \"Yes\");
             shown <string> c: @say(\"Yes\");",
        ),
        po,
    );
    assert_eq!([s.text("a"), s.text("b"), s.text("c")], ["3 of 8", "Yes", "Yes"]);
    assert!(unit::select_language("es"));
    assert_eq!([s.text("a"), s.text("b"), s.text("c")], ["de 8, 3", "Sí", "Yes"]);
}

#[test]
fn mistakes_say_where() {
    assert!(mistake(&window("Box { reader-name: \"x\"; }")).contains("reader-role"));
    let all = [
        ("Box { colour: red; }", "Box has no colour"),
        ("Rectangel { }", "there is no element Rectangel"),
        ("Text { text: \"a\"; }", "it has no color"),
        ("own <int> a: b;", "there is no b here"),
        ("own <int> a: \"x\" * 2;", "“*” with string"),
        ("own <length> a: 5;", "this is float, not length"),
        ("own <int> a: 1 @ 2;", "“;”"),
        ("Across { Box { x: 5px; } }", "the layout around already says its x"),
        ("Across { Box { width: 50%; } }", "a part of what is around"),
        ("states [ a when true: { } ]", "“states” is not supported"),
        ("a := Box {} a := Box {}", "there is another a"),
        ("Image { source: @picture(\"none.svg\"); }", "there is no picture"),
        ("Touch { clicked => { nothing(); } }", "there is no nothing here"),
        ("Timer { interval: 5px; }", "this is length, not duration"),
    ];
    for (inside, what) in all {
        let e = mistake(&format!("export component Main is Window {{\n    background: white;\n    {inside}\n}}"));
        assert!(e.contains(what), "{inside}: {e}");
        assert!(e.starts_with("3:") || e.starts_with("4:"), "{inside}: {e}");
    }
    assert!(
        mistake("component A { A { } } export component Main is Window { background: white; A { } }")
            .contains("itself inside")
    );
    assert!(mistake("export component Main is Window { }").contains("it has no background"));
    assert!(mistake("export component Main is Box { }").contains("not a window"));
}

/// An app over a kit: its files by `@kit`, its texts under the app's, and the
/// windows it has even if the app does not name them.
#[test]
fn an_app_over_a_kit() {
    let app = r#"
        import { Label } from "@kit";
        import { Sizes } from "@kit/sizes.ui";
        export component Main is Window {
            background: white;
            shown <length> wide: Sizes.big;
            shown <string> both: @say("App" => "Open") + " " + @say("Kit" => "Close");
            Label {}
        }
    "#;
    let f = Folder::new(app, "msgctxt \"App\"\nmsgid \"Open\"\nmsgstr \"Abrir\"\n");
    let kit = f.0.join("kit");
    std::fs::create_dir_all(kit.join("i18n")).unwrap();
    let write = |name: &str, text: &str| std::fs::write(kit.join(name), text).unwrap();
    write("sizes.ui", "export global Sizes { given <length> big: 40px; }");
    write("kit.ui", "export component Label is Text { color: #000000; text: @say(\"Kit\" => \"Close\"); }");
    write(
        "exports.ui",
        "import { Sizes } from \"sizes.ui\";\nexport { Sizes }\nexport component Main is Window { background: white; }\n\
         export component Settings is Window { background: white; }",
    );
    write(
        "i18n/es.po",
        "msgctxt \"Kit\"\nmsgid \"Close\"\nmsgstr \"Cerrar\"\n\nmsgctxt \"App\"\nmsgid \"Open\"\nmsgstr \"No\"\n",
    );
    let shown = run(f.compile_with(&[f.0.clone(), kit.join("i18n")], Some("kit/exports.ui")));
    assert_eq!(shown.num("wide"), 40.0);
    assert!(unit::select_language("es"));
    shown.settle();
    assert_eq!(shown.text("both"), "Abrir Cerrar");
    for has in ["gui::window!(Main, 0)", "gui::window!(Settings, 1)", "impl Sizes<'_>", "fn get_both"] {
        assert!(shown.api.contains(has), "no {has} in {}", shown.api);
    }
    assert_eq!(shown.api.matches("gui::window!(Main").count(), 1);
}

#[test]
fn a_library_that_is_not_there() {
    let f =
        Folder::new("import { X } from \"@other/x.ui\";\nexport component Main is Window { background: white; }", "");
    let e = f.compile().map(|_| ()).unwrap_err();
    assert!(e.contains("main.ui:1") && e.contains("there is no library @other"), "{e}");
}

/// A secret shows how long it is and nothing else, but it is written as any
/// other text.
#[test]
fn a_secret() {
    let s = show(
        r#"export component Main is Window {
            background: white;
            shared <string> written: "clave ñu";
            field := Input {
                color: black; selected-background: black; selected-color: white; font-size: 12px;
                x: 0px; y: 0px; width: 160px; height: 20px; secret: true; text <-> root.written;
                init => { self.focus(); }
            }
        }"#,
    );
    use axiokyn_gui::input::key;
    let press = |c: char| s.window.tell_event(WindowEvent::KeyPressed { text: c.to_string().into() });
    let key = |c: char| {
        press(c);
        s.window.tell_event(WindowEvent::KeyReleased { text: c.to_string().into() });
        s.settle();
    };
    key(key::END);
    key(key::BACKSPACE);
    key(key::LEFT);
    key('!');
    assert_eq!(s.text("written"), "clave !ñ");
    // A word at a time would say where its words are.
    press(key::CONTROL);
    key(key::LEFT);
    s.window.tell_event(WindowEvent::KeyReleased { text: key::CONTROL.to_string().into() });
    key('>');
    assert_eq!(s.text("written"), ">clave !ñ");
    // Nor is it copied.
    axiokyn_gui::field::copy("before");
    press(key::CONTROL);
    for c in ['a', 'c', 'x'] {
        key(c);
    }
    assert_eq!(s.text("written"), ">clave !ñ");
    key(key::END);
    key('v');
    s.window.tell_event(WindowEvent::KeyReleased { text: key::CONTROL.to_string().into() });
    assert_eq!(s.text("written"), ">clave !ñbefore");
    let field = s.window.focused().unwrap();
    assert_eq!(axiokyn_gui::field::seen(&field.tree, field.node).as_str(), "•".repeat(15));
    let click = |x| {
        s.click(x, 10.0);
        axiokyn_gui::field::told(&field.tree, field.node, 3 * 8)
    };
    assert_eq!(click(1.0), ">clave !".len());
    key('0');
    assert!(s.text("written").starts_with("0>"));
}

/// What some code of the app draws, and hears before anything else.
#[test]
fn a_window_with_an_author() {
    use axiokyn_gui::author::Author;
    use axiokyn_gui::draw::{Rect, Region};
    use axiokyn_gui::paint::Look;
    use axiokyn_gui::pieces::Piece;
    use axiokyn_gui::pointer::{Event, Kind};
    use axiokyn_gui::{Color, Image};
    use std::cell::RefCell;

    #[derive(Default)]
    struct Who {
        frames: RefCell<u32>,
        heard: RefCell<Vec<[f32; 2]>>,
    }
    impl Author for Who {
        fn frame(&self, _: &Rc<Window>) {
            *self.frames.borrow_mut() += 1;
        }
        fn mouse(&self, _: &Rc<Window>, e: &Event) -> bool {
            if e.kind == Kind::Press {
                self.heard.borrow_mut().push(e.at);
            }
            e.at[0] < 100.0
        }
        fn key(&self, _: &Rc<Window>, _: &axiokyn_gui::input::Key, _: bool) -> bool {
            false
        }
    }

    let s = show(
        r#"export component Main is Window {
            background: white;
            given <image> drawn;
            shown <int> clicks: area.times;
            area := Touch { own <int> times; clicked => { self.times += 1; } }
            Image { x: 10px; y: 0px; width: 390px; height: 300px; source: root.drawn; }
        }"#,
    );
    let who = Rc::new(Who::default());
    s.window.set_author(who.clone());
    s.click(50.0, 10.0);
    s.click(150.0, 10.0);
    assert_eq!((s.num("clicks"), who.heard.borrow().len()), (1.0, 2));
    assert!(!s.window.wants_paint());
    s.window.ask_frame();
    assert!(s.window.wants_paint());
    let frames = *who.frames.borrow();
    s.window.prepare();
    assert_eq!((*who.frames.borrow(), s.window.wants_paint()), (frames + 1, false));

    let piece = |x: f32, color| Piece {
        place: [x, 0.0, 10.0, 10.0],
        clip: [0.0, 0.0, 390.0, 5.0],
        alpha: 1.0,
        look: Look::Fill(Color::from_bits(color).into()),
    };
    let red = 0xffff_0000;
    let put = |all: Vec<Piece>| {
        s.set("drawn", Image::from_pieces([390, 300], all.into()));
        // (`set` has prepared it: what it said is lost.)
    };
    let changed = |all: Vec<Piece>| {
        s.root.set(s.slot("set_drawn"), Image::from_pieces([390, 300], all.into()));
        s.window.prepare().areas().to_vec()
    };
    put(vec![piece(0.0, red), piece(20.0, red), piece(40.0, red)]);
    let mut out = vec![0u32; 400 * 300];
    let mut region = Region::default();
    region.add(Rect::new(0, 0, 400, 300));
    s.window.paint(&mut out, 400, &region);
    let row = |y: usize| (0..60).map(|x| out[y * 400 + x] == red).collect::<Vec<_>>();
    assert_eq!(row(4), (0..60).map(|x| x / 10 % 2 == 1).collect::<Vec<_>>());
    assert!(!row(5).contains(&true), "it is cut there");
    // Only what is not the same is painted again.
    let all = || vec![piece(0.0, red), piece(20.0, red), piece(40.0, red)];
    assert!(changed(all()).is_empty());
    let mut one = all();
    one[1] = piece(20.0, 0xff00_ff00);
    assert_eq!(changed(one.clone()), [Rect::new(30, 0, 40, 5)]);
    one.remove(1);
    assert_eq!(changed(one.clone()), [Rect::new(30, 0, 40, 5)]);
    one.insert(0, piece(60.0, red));
    assert_eq!(changed(one), [Rect::new(70, 0, 80, 5)]);

    // Some that go together, twice as large and with round corners.
    use axiokyn_gui::paint::Frame;
    use axiokyn_gui::pieces::Group;
    let whole = [0.0, 0.0, 390.0, 300.0];
    let group = |inside: Vec<Piece>| Piece {
        place: [100.0, 100.0, 60.0, 40.0],
        clip: whole,
        alpha: 1.0,
        look: Look::Group(Rc::new(Group {
            frame: Some(Frame { border: 0.0, radius: [10.0; 4] }),
            zoom: 2.0,
            moving: false,
            pieces: inside.into(),
        })),
    };
    let inside = |x: f32, color| Piece { place: [x, 0.0, 10.0, 90.0], clip: whole, ..piece(x, color) };
    let two = || vec![inside(0.0, red), inside(20.0, red)];
    put(vec![group(two())]);
    let mut region = Region::default();
    region.add(Rect::new(0, 0, 400, 300));
    s.window.paint(&mut out, 400, &region);
    let at = |x: usize, y: usize| out[y * 400 + x] == red;
    assert!(!at(110, 100) && at(120, 100) && at(110, 120), "its corner is cut");
    assert!(at(129, 120) && !at(130, 120) && at(150, 120) && at(169, 120) && !at(170, 120));
    assert!(at(120, 139) && !at(120, 140), "nothing goes out of it");
    // Only what changed inside is painted again.
    assert!(changed(vec![group(two())]).is_empty());
    let mut other = two();
    other[0] = inside(0.0, 0xff00_ff00);
    assert_eq!(changed(vec![group(other)]), [Rect::new(110, 100, 130, 140)]);
}
