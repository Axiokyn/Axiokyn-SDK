use super::*;
use axiokyn_base::font::Font;

static NORMAL: &[u8] = include_bytes!("../../../kit/fonts/inter/inter.ttf");
static BOLD: &[u8] = include_bytes!("../../../kit/fonts/sora/sora.ttf");

/// A text in the fonts that are here, whatever the system has.
fn text(text: &str, wrap: Wrap) -> Text {
    LETTERS.with(|l| *l.borrow_mut() = Some(Letters::new(fonts::Fonts::with([NORMAL].into_iter()))));
    let style = Style { family: "Inter".into(), size: 20.0, ..Default::default() };
    Text::new(text.into(), style, wrap, 1.0)
}

fn space(width: f32, height: f32, elide: bool) -> Space {
    Space { width, height, elide, ..Default::default() }
}

/// The bytes each line has.
fn lines(t: &mut Text, width: f32) -> Vec<String> {
    t.size(Some(width));
    let all = t.lines().map(|(i, k, _)| {
        let p = &t.paragraphs[i];
        let own = &t.text[p.range.clone()];
        own[p.bytes(own, &p.lines[k])].to_string()
    });
    all.collect()
}

#[test]
fn lines_are_cut_between_words() {
    let mut t = text("one two  three\nfour", Wrap::Word);
    let [word, all] = t.widths();
    assert_eq!(lines(&mut t, all + 1.0), ["one two  three", "four"]);
    // Two spaces at the end of a line need no place.
    let two = text("one two", Wrap::Word).size(None)[0];
    assert_eq!(lines(&mut t, two), ["one two  ", "three", "four"]);
    assert_eq!(lines(&mut t, two - 1.0), ["one ", "two  ", "three", "four"]);
    let three = text("three", Wrap::Word).size(None)[0];
    assert_eq!(word, three);
    // A word that does not fit is cut, but there is always a letter in a line.
    assert_eq!(lines(&mut t, three - 1.0)[2..], ["thre", "e", "four"]);
    assert_eq!(lines(&mut t, 0.0).len(), "onetwothreefour".len());
    // In between any two letters, and nowhere.
    let mut t = text("one two", Wrap::Char);
    assert_eq!(lines(&mut t, two - 1.0), ["one tw", "o"]);
    assert_eq!(lines(&mut text("one two", Wrap::No), 5.0), ["one two"]);
    assert_eq!(lines(&mut text("", Wrap::Word), 5.0), [""]);
}

#[test]
fn letters_apart() {
    let mut t = text("abc", Wrap::No);
    let width = t.size(None)[0];
    let style = Style { spacing: 3.0, ..t.style.clone() };
    let mut apart = Text::new(t.text.clone(), style, Wrap::No, 1.0);
    assert_eq!(apart.size(None)[0], width + 9.0);
    // Twice as many pixels, the same size.
    let mut big = Text::new(t.text.clone(), t.style.clone(), Wrap::No, 2.0);
    assert!((big.size(None)[0] - width).abs() < 0.01);
}

/// A click where the caret is leaves it where it is.
#[test]
fn the_caret_and_the_mouse_agree() {
    for (what, width) in [("one two  three\nfour\n\nfive", 90.0), ("a\u{301}e\u{301} x", 500.0), ("ab אבג cd", 500.0)]
    {
        let mut t = text(what, Wrap::Word);
        let s = space(width, 500.0, false);
        let mut places = Vec::new();
        let starts: Vec<usize> = axiokyn_base::unicode::graphemes(what).map(|(i, _)| i).chain([what.len()]).collect();
        for &at in &starts {
            let [x, y, _, h] = t.caret(&s, at, false, 1.0);
            let (found, above) = t.byte_at(&s, x, y + h / 2.0);
            assert_eq!(t.caret(&s, found, above, 1.0)[..2], [x, y], "{what:?} {at} {found}");
            places.push((at, x, y));
        }
        // Out of the text it is at its nearest end.
        assert_eq!(t.byte_at(&s, -5.0, 1.0).0, 0);
        assert_eq!(t.byte_at(&s, 499.0, 499.0).0, what.len());
        // And each one has a place of its own, but for where two ways meet.
        places.dedup_by_key(|p| (p.1, p.2));
        assert!(places.len() + 1 >= starts.len(), "{places:?}");
    }
}

#[test]
fn what_is_read_from_the_right() {
    // The letters are the bytes 3, 5 and 7, and the first one is at the right.
    let mut t = text("ab אבג cd", Wrap::No);
    let s = space(500.0, 100.0, false);
    let x = [3, 5, 7].map(|at| t.caret(&s, at, false, 1.0)[0]);
    assert!(x[0] > x[1] && x[1] > x[2], "{x:?}");
    // From inside of one way to inside of the other there are two pieces.
    let selected = |t: &mut Text, r: Range<usize>| {
        t.place(&s, &Marks { selected: r, caret: None }).selected.iter().map(|a| a[2]).collect::<Vec<_>>()
    };
    assert_eq!(selected(&mut t, 0..12).len(), 1);
    assert_eq!(selected(&mut t, 1..5).len(), 2);
    assert_eq!(selected(&mut t, 5..5).len(), 0);
    // A paragraph that starts that way goes to the right side.
    let mut t = text("אבג ab", Wrap::Word);
    let width = t.size(None)[0];
    let first = t.caret(&s, 0, false, 1.0)[0];
    t.cut(Some(500.0), Side::End, false);
    assert!(first > 0.0 && (t.paragraphs[0].lines[0].x + width - 500.0).abs() < 0.01);
}

/// The letters of each line, from its height; and how far they go.
fn painted(t: &mut Text, s: &Space) -> Vec<(i32, usize, u16)> {
    let p = t.place(s, &Marks::default());
    let mut out: Vec<(i32, usize, u16)> = Vec::new();
    for l in &p.letters {
        assert!(!s.elide || l.x < s.width, "{} is out of {}", l.x, s.width);
        match out.last_mut().filter(|o| o.0 == l.y as i32) {
            Some(o) => (o.1, o.2) = (o.1 + 1, l.id.get()),
            None => out.push((l.y as i32, 1, l.id.get())),
        }
    }
    out
}

#[test]
fn what_does_not_fit_ends_in_dots() {
    let dots = Font::read(NORMAL, 0).unwrap().glyph('…').unwrap();
    let mut t = text("one two three\nfour\nfive six seven", Wrap::No);
    let height = t.size(None)[1];
    let one = height / 3.0;
    let ends = |t: &mut Text, s: &Space| painted(t, s).iter().map(|l| l.2 == dots).collect::<Vec<_>>();
    // Everything fits; the long ones do not; some lines do not; none does, and
    // the first one is painted all the same.
    assert_eq!(ends(&mut t, &space(500.0, height, true)), [false; 3]);
    assert_eq!(ends(&mut t, &space(70.0, height, true)), [true, false, true]);
    assert_eq!(ends(&mut t, &space(500.0, one * 2.0, true)), [false, true]);
    assert_eq!(ends(&mut t, &space(500.0, 3.0, true)), [true]);
    // Without dots it is all there, to be cut by who paints it.
    let s = space(70.0, one, false);
    assert_eq!(ends(&mut t, &s), [false; 3]);
    assert!(t.place(&s, &Marks::default()).clipped && !t.place(&space(70.0, one, true), &Marks::default()).clipped);
    // In less than what the dots take there are only the dots.
    assert_eq!(painted(&mut t, &space(4.0, one, true)).iter().map(|l| l.1).collect::<Vec<_>>(), [1]);
    // Words that go to the next line, with the last one that fits cut.
    let mut t = text("one two three four five six", Wrap::Word);
    assert_eq!(ends(&mut t, &space(75.0, one * 2.0, true)), [false, true]);
}

#[test]
fn the_font_that_is_asked_for() {
    let mut f = fonts::Fonts::with([NORMAL, BOLD].into_iter());
    let mut place = |name: &str, weight| {
        let family = f.family(&name.into(), weight).unwrap();
        let face = &f.faces[f.usual(family) as usize];
        (face.font.weights(), face.place.first().copied().unwrap_or(0))
    };
    let inter = [0, 300, 500, 600, 900].map(|w| place("inter", w));
    assert_eq!(inter, [0, 0, 5461, 10923, 16384].map(|at| ([400, 700], at)));
    assert_eq!(place("Sora", 400), ([700; 2], 0));
    let family = f.family(&"Inter".into(), 0).unwrap();
    let mut face = |s: &str| f.choose(family, s, axiokyn_base::unicode::kind(s.chars().next().unwrap()).script());
    let own = face("a");
    assert_eq!(["é", "e\u{301}", "ж", " ", "\u{200b}"].map(&mut face), [own; 5]);
    // The ones it does not have are of another font, if there is one.
    let other = face("한");
    let font = |i: u32, f: &fonts::Fonts| f.faces[i as usize].font.glyph('한').is_some();
    assert!(other == own || font(other, &f));
}

/// A family can say what is asked of the font: figures all as wide.
#[test]
fn what_a_family_asks_for() {
    let t = text("111", Wrap::No);
    let long = |family: &str, text: &str| {
        let style = Style { family: family.into(), ..t.style.clone() };
        Text::new(text.into(), style, Wrap::No, 1.0).size(None)[0]
    };
    assert!(long("Inter", "111") < long("Inter", "888") - 1.0);
    let all = [("Inter:tnum", "111"), ("Inter:tnum", "888"), ("inter: zzzz, tnum", "111")];
    assert_eq!(all.map(|(family, text)| long(family, text)), [long("Inter:tnum", "407"); 3]);
    assert_eq!(long("Inter:tnum", "abc"), long("Inter", "abc"));
    assert_eq!(long("Inter:", "111"), long("Inter", "111"));
}

/// Lines as tall as someone says.
#[test]
fn the_height_of_a_line() {
    let _ = text("1", Wrap::No);
    for (size, height) in [(12.0, 18.0), (13.0, 20.0), (30.0, 22.0)] {
        for scale in [1.0, 1.25, 2.0] {
            let style = Style { family: "Inter".into(), size, ..Default::default() };
            let line = line_for(&style, height, scale);
            let mut t = Text::new("a\nb\nc".into(), Style { line, ..style }, Wrap::No, scale);
            assert!((t.size(None)[1] - height * 3.0).abs() < 0.01, "{:?}", t.size(None));
        }
    }
}

#[test]
fn letters_for_who_lays_its_own_lines() {
    let mut t = text("fi x", Wrap::No);
    let width = t.size(None)[0];
    let (all, long) = letters("fi x", &t.style);
    assert!((long - width).abs() < 0.01, "{long} {width}");
    assert_eq!(all.iter().map(|l| l.at).collect::<Vec<_>>(), [0, 1, 2, 3]);
    assert!(all.windows(2).all(|w| (w[0].x + w[0].width - w[1].x).abs() < 0.01));
    assert_eq!(letters("", &t.style), (Vec::new(), 0.0));
    // What is the same is kept together.
    let mut w = Written::default();
    let red = Color::from_bits(0xffff_0000);
    all.iter().for_each(|l| w.push(*l, 20.0, 0.0, if l.at < 2 { red } else { Color::default() }));
    assert_eq!(w.runs.iter().map(|r| r.count).collect::<Vec<_>>(), [2, 2]);
    assert!(w == w.clone() && w != Written::default());
}
