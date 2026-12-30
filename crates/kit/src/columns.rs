// SPDX-License-Identifier: GPL-3.0-or-later
//! The columns of a table: the order, the widths and which ones are shown as
//! someone left them, and how wide each one is in the room there is.

/// A column as the app wants it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Wanted {
    pub id: String,
    /// Its width until someone changes it, and the least it can have.
    pub width: f32,
    pub least: f32,
    /// It takes the room that is left over.
    pub fills: bool,
    /// Not shown until someone asks for it.
    pub hidden: bool,
}

/// A column in its place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    /// Which one it is of the ones the app wants.
    pub at: usize,
    pub x: f32,
    pub width: f32,
}

#[derive(Clone, Debug, PartialEq)]
struct Entry {
    at: usize,
    width: Option<f32>,
    hidden: bool,
}

/// All of them, in the order they are shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Columns {
    wanted: Vec<Wanted>,
    entries: Vec<Entry>,
}

const WIDEST: f32 = 4000.0;

impl Columns {
    /// The app's, as `kept` says someone left them: "name:260", "-size" (not
    /// shown). One it does not know is where the app has it.
    pub fn new(wanted: Vec<Wanted>, kept: &[String]) -> Self {
        let mut entries: Vec<Entry> = Vec::new();
        for k in kept {
            let (hidden, k) = k.strip_prefix('-').map_or((false, k.as_str()), |k| (true, k));
            let (id, width) = k.rsplit_once(':').map_or((k, None), |(id, w)| (id, w.parse().ok()));
            let Some(at) = wanted.iter().position(|w| w.id == id) else { continue };
            if entries.iter().all(|e| e.at != at) {
                entries.push(Entry { at, width: width.filter(|w: &f32| w.is_finite() && *w > 0.0), hidden });
            }
        }
        for (at, w) in wanted.iter().enumerate() {
            if entries.iter().all(|e| e.at != at) {
                let after = entries.iter().position(|e| at > 0 && e.at == at - 1);
                entries.insert(after.map_or(0, |i| i + 1), Entry { at, width: None, hidden: w.hidden });
            }
        }
        let mut all = Columns { wanted, entries };
        if !all.entries.is_empty() && all.entries.iter().all(|e| e.hidden) {
            all.entries[0].hidden = false;
        }
        all
    }

    /// To be kept.
    pub fn kept(&self) -> Vec<String> {
        let entry = |e: &Entry| {
            let hidden = if e.hidden { "-" } else { "" };
            let width = e.width.map_or(String::new(), |w| format!(":{w:.0}"));
            format!("{hidden}{}{width}", self.wanted[e.at].id)
        };
        self.entries.iter().map(entry).collect()
    }

    /// As the app wants them.
    pub fn reset(&mut self) {
        *self = Self::new(std::mem::take(&mut self.wanted), &[]);
    }

    fn shown(&self) -> impl Iterator<Item = usize> {
        (0..self.entries.len()).filter(|i| !self.entries[*i].hidden)
    }

    /// Which ones there are, as the app wants them, and whether they show.
    pub fn all(&self) -> impl Iterator<Item = (usize, bool)> {
        self.entries.iter().map(|e| (e.at, !e.hidden))
    }

    /// Shows one of the app's, or not. The last one stays.
    pub fn toggle(&mut self, at: usize) {
        let shown = self.shown().count();
        if let Some(e) = self.entries.iter_mut().find(|e| e.at == at) {
            e.hidden = !e.hidden && shown > 1;
        }
    }

    /// The width of the one shown in the place `place`; None, its own.
    pub fn resize(&mut self, place: usize, width: Option<f32>) {
        let Some(i) = self.shown().nth(place) else { return };
        let least = self.wanted[self.entries[i].at].least;
        self.entries[i].width = width.map(|w| w.round().clamp(least, WIDEST.max(least)));
    }

    /// Moves the one shown in the place `from` to before the one in `to`.
    pub fn go(&mut self, from: usize, to: usize) {
        let shown: Vec<usize> = self.shown().collect();
        if from >= shown.len() || to == from || to == from + 1 {
            return;
        }
        let end = shown.get(to).copied().unwrap_or(self.entries.len());
        let e = self.entries.remove(shown[from]);
        self.entries.insert(if end > shown[from] { end - 1 } else { end }, e);
    }

    /// Where one carried to `x` would go: past the middle of a column, after
    /// it.
    pub fn place(shown: &[Shown], x: f32) -> usize {
        shown.iter().filter(|c| x > c.x + c.width / 2.0).count()
    }

    /// Those that show, in this much room. What is left over goes to the
    /// first that fills until someone gives it a width, and then to the last
    /// one; with too little, that one gives way first and then the others
    /// alike, none under its least.
    pub fn lay_out(&self, room: f32) -> Vec<Shown> {
        let all: Vec<&Entry> = self.shown().map(|i| &self.entries[i]).collect();
        let Some(last) = all.len().checked_sub(1) else { return Vec::new() };
        let flex = all.iter().position(|e| self.wanted[e.at].fills && e.width.is_none()).unwrap_or(last);
        let least = |e: &Entry| self.wanted[e.at].least.max(1.0);
        let own = |e: &Entry| e.width.unwrap_or(self.wanted[e.at].width).max(least(e));
        let others = || all.iter().enumerate().filter(|(i, _)| *i != flex).map(|(_, e)| *e);
        let taken: f32 = others().map(own).sum();
        let slack: f32 = others().map(|e| own(e) - least(e)).sum();
        // One that fills has no width of its own to defend.
        let wants = if self.wanted[all[flex].at].fills { least(all[flex]) } else { own(all[flex]) };
        let wants = if room - taken < wants { least(all[flex]) } else { wants };
        let missing = (taken + wants - room).max(0.0);
        let ratio = if slack > 0.0 { (missing / slack).min(1.0) } else { 0.0 };
        let mut widths: Vec<f32> = all.iter().map(|e| (own(e) - (own(e) - least(e)) * ratio).floor()).collect();
        let rest: f32 = widths.iter().enumerate().filter(|(i, _)| *i != flex).map(|(_, w)| w).sum();
        widths[flex] = (room - rest).floor().max(wants);
        let mut x = 0.0;
        let place = |(e, width): (&&Entry, f32)| {
            let shown = Shown { at: e.at, x, width };
            x += width;
            shown
        };
        all.iter().zip(widths).map(place).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wanted() -> Vec<Wanted> {
        let one = |id: &str, width, fills| Wanted { id: id.into(), width, least: 50.0, fills, hidden: false };
        vec![one("name", 200.0, true), one("kind", 100.0, false), one("size", 80.0, false)]
    }
    fn widths(c: &Columns, room: f32) -> Vec<f32> {
        c.lay_out(room).iter().map(|s| s.width).collect()
    }

    #[test]
    fn what_is_left_over() {
        let mut c = Columns::new(wanted(), &[]);
        assert_eq!(widths(&c, 500.0), [320.0, 100.0, 80.0]);
        // Someone gives it a width: the last one takes the rest.
        c.resize(0, Some(200.4));
        assert_eq!(widths(&c, 500.0), [200.0, 100.0, 200.0]);
        c.resize(0, Some(3.0));
        assert_eq!(widths(&c, 500.0)[0], 50.0, "its least");
        c.resize(0, None);
        assert_eq!(widths(&c, 500.0), [320.0, 100.0, 80.0]);
        assert_eq!(c.lay_out(500.0).iter().map(|s| s.x).collect::<Vec<_>>(), [0.0, 320.0, 420.0]);
    }

    #[test]
    fn too_little_room() {
        let c = Columns::new(wanted(), &[]);
        assert_eq!(widths(&c, 230.0), [50.0, 100.0, 80.0], "the one that fills gives way first");
        assert_eq!(widths(&c, 190.0), [50.0, 75.0, 65.0], "then the others");
        assert_eq!(widths(&c, 100.0), [50.0, 50.0, 50.0], "none under its least");
        assert!(Columns::new(Vec::new(), &[]).lay_out(100.0).is_empty());
    }

    #[test]
    fn as_they_were_left() {
        let mut c = Columns::new(wanted(), &[]);
        c.resize(1, Some(130.0));
        c.go(2, 0);
        c.toggle(0);
        let kept = c.kept();
        assert_eq!(kept, ["size", "-name", "kind:130"]);
        assert_eq!(Columns::new(wanted(), &kept), c);
        // One that is new, one that is gone, and nonsense.
        let kept: Vec<String> = ["old:20", "size:x", "name", "name:3"].map(String::from).into();
        assert_eq!(Columns::new(wanted(), &kept).kept(), ["size", "name", "kind"]);
        c.reset();
        assert_eq!(c, Columns::new(wanted(), &[]));
    }

    #[test]
    fn they_go_where_they_are_let_go() {
        let order = |from, to| {
            let mut c = Columns::new(wanted(), &[]);
            c.go(from, to);
            c.kept().join(" ")
        };
        assert_eq!(order(0, 2), "kind name size");
        assert_eq!(order(0, 3), "kind size name");
        assert_eq!(order(2, 0), "size name kind");
        assert_eq!(order(1, 1), "name kind size");
        assert_eq!(order(1, 2), "name kind size");
        assert_eq!(order(5, 0), "name kind size");
        let shown = Columns::new(wanted(), &[]).lay_out(500.0);
        assert_eq!([10.0, 200.0, 380.0, 499.0].map(|x| Columns::place(&shown, x)), [0, 1, 2, 3]);
    }

    #[test]
    fn one_always_shows() {
        let mut c = Columns::new(wanted(), &[]);
        (0..3).for_each(|at| c.toggle(at));
        assert_eq!(c.kept(), ["-name", "-kind", "size"]);
        c.toggle(0);
        assert_eq!(c.all().collect::<Vec<_>>(), [(0, true), (1, false), (2, true)]);
        let kept: Vec<String> = ["-name", "-kind", "-size"].map(String::from).into();
        assert_eq!(Columns::new(wanted(), &kept).lay_out(100.0).len(), 1);
    }
}
