//! A picture made of the same things as a design: boxes, texts, pictures and
//! lines, each one where the app says ([`crate::Image::from_pieces`]). It is
//! painted at the scale of the window, and when it changes only the pieces that
//! are not the same are painted again.

use crate::draw::Rect;
use crate::image::{PixelRgba, Pixels};
use crate::paint::{Frame, Look, Painter};
use std::collections::HashMap;
use std::rc::Rc;

/// In units, from the start of the picture: x, y, width and height.
#[derive(Clone, PartialEq)]
pub struct Piece {
    pub place: [f32; 4],
    /// Nothing of it is seen out of here.
    pub clip: [f32; 4],
    /// How much of its colours is left, from 0 to 1.
    pub alpha: f32,
    /// `Clip` and `Fade` do nothing here: what has others inside is a `Group`.
    pub look: Look,
}

/// From the back to the front.
#[derive(Clone, Default)]
pub struct Pieces(Rc<[Piece]>);

/// Pieces that go together, counted from the corner of theirs. Nothing of them
/// is seen out of it.
#[derive(PartialEq)]
pub struct Group {
    /// Its corners cut them too, and its border is not painted over.
    pub frame: Option<Frame>,
    /// How many times as large they are painted.
    pub zoom: f32,
    /// It is on its way to another size, a bit larger or smaller at every frame:
    /// what it has already painted at one near it will do until it gets there.
    pub moving: bool,
    pub pieces: Pieces,
}

/// What is not the same in some pieces.
pub(crate) enum Change<'p> {
    /// All of it, in the new ones or in the old.
    Whole(&'p Piece),
    /// Only something inside of a group, which is in the same place: the new
    /// one and the old one.
    Inside(&'p Piece, &'p Piece),
}

impl From<Vec<Piece>> for Pieces {
    fn from(all: Vec<Piece>) -> Self {
        Self(all.into())
    }
}

impl std::ops::Deref for Pieces {
    type Target = [Piece];
    fn deref(&self) -> &[Piece] {
        &self.0
    }
}

impl PartialEq for Pieces {
    fn eq(&self, o: &Self) -> bool {
        Rc::ptr_eq(&self.0, &o.0)
    }
}

impl Piece {
    /// Something that is the same for two equal ones.
    fn mark(&self) -> u64 {
        let all = [self.place, self.clip].into_iter().flatten().chain([self.alpha]);
        all.fold(0xcbf2_9ce4_8422_2325, |h, v| (h ^ v.to_bits() as u64).wrapping_mul(0x0000_0100_0000_01b3))
    }

    /// Two groups that can only differ in what they have inside.
    fn is_twin(&self, o: &Self) -> bool {
        let same = (self.place, self.clip, self.alpha) == (o.place, o.clip, o.alpha);
        matches!((&self.look, &o.look), (Look::Group(a), Look::Group(b))
            if same && (a.frame, a.zoom, a.moving) == (b.frame, b.zoom, b.moving))
    }
}

impl Pieces {
    /// A picture of them, without a window: `width` by `height` pixels, `scale`
    /// of them in a unit. Its colours are multiplied by their alpha, and where
    /// there is nothing it is see-through.
    pub fn picture(&self, [width, height]: [u32; 2], scale: f32) -> Pixels {
        let mut all = vec![0; width as usize * height as usize];
        let size = [width as i32, height as i32];
        let whole = [Rect::new(0, 0, size[0], size[1])];
        crate::text::begin_frame();
        crate::noted::paint(&mut all, width as usize, &whole, |s| Painter::new(size, scale, s).pieces(self));
        let mut out = Pixels::new(width, height);
        for (to, p) in out.pixels_mut().iter_mut().zip(all) {
            let [b, g, r, a] = p.to_le_bytes();
            *to = PixelRgba::new(r, g, b, a);
        }
        out
    }

    /// What was painted for `old` and is not the same now.
    pub(crate) fn changes<'p>(&'p self, old: &'p Self, add: &mut dyn FnMut(Change<'p>)) {
        let same = self.iter().zip(old.iter()).take_while(|(a, b)| a == b).count();
        let (new, old) = (&self[same..], &old[same..]);
        let same = new.iter().rev().zip(old.iter().rev()).take_while(|(a, b)| a == b).count();
        let (new, old) = (&new[..new.len() - same], &old[..old.len() - same]);

        // Those that are in both, in the same order, are as they were.
        let mut places: HashMap<u64, Vec<usize>> = HashMap::new();
        old.iter().enumerate().rev().for_each(|(i, p)| places.entry(p.mark()).or_default().push(i));
        let mut next = 0;
        for p in new {
            let found = places.get_mut(&p.mark()).and_then(|all| {
                while all.last().is_some_and(|i| *i < next) {
                    all.pop();
                }
                let find = |so: fn(&Piece, &Piece) -> bool| all.iter().rev().copied().find(|i| so(&old[*i], p));
                find(|a, b| a == b).map(|i| (i, false)).or_else(|| find(Piece::is_twin).map(|i| (i, true)))
            });
            match found {
                Some((i, inside)) => {
                    old[next..i].iter().for_each(|p| add(Change::Whole(p)));
                    if inside {
                        add(Change::Inside(p, &old[i]));
                    }
                    next = i + 1;
                }
                None => add(Change::Whole(p)),
            }
        }
        old[next..].iter().for_each(|p| add(Change::Whole(p)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Brush, Color};

    #[test]
    fn a_picture_without_a_window() {
        let piece = |place, look| Piece { place, clip: [0.0, 0.0, 20.0, 20.0], alpha: 0.5, look };
        let red = |x: f32| piece([x, 0.0, 10.0, 10.0], Look::Fill(Brush::Solid(Color::rgb(255, 0, 0))));
        let frame = Some(Frame { border: 0.0, radius: [5.0; 4] });
        let group = Look::Group(Rc::new(Group { frame, zoom: 1.0, moving: false, pieces: vec![red(0.0)].into() }));
        let all = Pieces::from(vec![red(0.0), piece([10.0, 10.0, 10.0, 10.0], group)]);
        let p = all.picture([40, 40], 2.0);
        let at = |x: usize, y: usize| {
            let p = p.as_slice()[y * 40 + x];
            [p.r, p.g, p.b, p.a]
        };
        assert_eq!((at(0, 0), at(19, 19)), ([128, 0, 0, 128], [128, 0, 0, 128]));
        assert_eq!((at(20, 19), at(20, 20), at(39, 39)), ([0; 4], [0; 4], [0; 4]));
        // Its alpha counts twice there: the one of the group and its own.
        assert_eq!(at(30, 30), [64, 0, 0, 64]);
    }
}
