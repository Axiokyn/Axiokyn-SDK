//! A picture made of the same things as a design: boxes, texts, pictures and
//! lines, each one where the app says ([`crate::Image::from_pieces`]). It is
//! painted at the scale of the window, and when it changes only the pieces that
//! are not the same are painted again.

use crate::draw::{Rect, Region};
use crate::paint::Look;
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
    /// `Clip` and `Fade` do nothing here, as it has nothing inside.
    pub look: Look,
}

/// From the back to the front.
#[derive(Clone, Default)]
pub struct Pieces(Rc<[Piece]>);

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
}

impl Pieces {
    /// What was painted for `old` and is not the same now. `drawn`: the pixels
    /// of a piece, if any is seen.
    pub(crate) fn changes(&self, old: &Self, drawn: impl Fn(&Piece) -> Option<Rect>, region: &mut Region) {
        let same = self.iter().zip(old.iter()).take_while(|(a, b)| a == b).count();
        let (new, old) = (&self[same..], &old[same..]);
        let same = new.iter().rev().zip(old.iter().rev()).take_while(|(a, b)| a == b).count();
        let (new, old) = (&new[..new.len() - same], &old[..old.len() - same]);
        let mut add = |p: &Piece| drawn(p).into_iter().for_each(|r| region.add(r));

        // Those that are in both, in the same order, are as they were.
        let mut places: HashMap<u64, Vec<usize>> = HashMap::new();
        old.iter().enumerate().rev().for_each(|(i, p)| places.entry(p.mark()).or_default().push(i));
        let mut next = 0;
        for p in new {
            let found = places.get_mut(&p.mark()).and_then(|all| {
                while all.last().is_some_and(|i| *i < next) {
                    all.pop();
                }
                all.iter().rev().copied().find(|i| old[*i] == *p)
            });
            match found {
                Some(i) => {
                    old[next..i].iter().for_each(&mut add);
                    next = i + 1;
                }
                None => add(p),
            }
        }
        old[next..].iter().for_each(add);
    }
}
