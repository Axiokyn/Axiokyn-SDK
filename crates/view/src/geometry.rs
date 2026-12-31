//! Lengths, places and sizes. All of them are in units: a pixel of a screen
//! that is not scaled.

use std::fmt;
use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};

#[derive(Clone, Copy, PartialEq, PartialOrd, Default)]
pub struct Pixels(pub f32);

pub const fn px(v: f32) -> Pixels {
    Pixels(v)
}

impl Pixels {
    pub const ZERO: Self = Self(0.0);
    pub const MAX: Self = Self(f32::MAX);

    pub fn as_f32(self) -> f32 {
        self.0
    }
    pub fn floor(self) -> Self {
        Self(self.0.floor())
    }
    pub fn ceil(self) -> Self {
        Self(self.0.ceil())
    }
    pub fn round(self) -> Self {
        Self(self.0.round())
    }
    pub fn abs(self) -> Self {
        Self(self.0.abs())
    }
    pub fn min(self, o: Self) -> Self {
        Self(self.0.min(o.0))
    }
    pub fn max(self, o: Self) -> Self {
        Self(self.0.max(o.0))
    }
    pub fn clamp(self, least: Self, most: Self) -> Self {
        Self(self.0.clamp(least.0, most.0))
    }
}

impl fmt::Debug for Pixels {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}px", self.0)
    }
}
impl fmt::Display for Pixels {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}px", self.0)
    }
}
impl From<Pixels> for f32 {
    fn from(p: Pixels) -> Self {
        p.0
    }
}
impl From<Pixels> for f64 {
    fn from(p: Pixels) -> Self {
        p.0 as f64
    }
}
impl From<f32> for Pixels {
    fn from(v: f32) -> Self {
        Self(v)
    }
}
impl Add for Pixels {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self(self.0 + o.0)
    }
}
impl Sub for Pixels {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self(self.0 - o.0)
    }
}
impl AddAssign for Pixels {
    fn add_assign(&mut self, o: Self) {
        self.0 += o.0;
    }
}
impl SubAssign for Pixels {
    fn sub_assign(&mut self, o: Self) {
        self.0 -= o.0;
    }
}
impl Neg for Pixels {
    type Output = Self;
    fn neg(self) -> Self {
        Self(-self.0)
    }
}
impl Mul<f32> for Pixels {
    type Output = Self;
    fn mul(self, by: f32) -> Self {
        Self(self.0 * by)
    }
}
impl Mul<Pixels> for f32 {
    type Output = Pixels;
    fn mul(self, p: Pixels) -> Pixels {
        Pixels(self * p.0)
    }
}
impl Div<f32> for Pixels {
    type Output = Self;
    fn div(self, by: f32) -> Self {
        Self(self.0 / by)
    }
}
impl Div for Pixels {
    type Output = f32;
    fn div(self, by: Self) -> f32 {
        self.0 / by.0
    }
}
impl std::iter::Sum for Pixels {
    fn sum<I: Iterator<Item = Self>>(all: I) -> Self {
        Self(all.map(|p| p.0).sum())
    }
}

/// A length that is known, or a part of the one around it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum DefiniteLength {
    Px(f32),
    /// 1: all of it.
    Part(f32),
}

impl Default for DefiniteLength {
    fn default() -> Self {
        Self::Px(0.0)
    }
}

impl DefiniteLength {
    /// `None` for a part of what is not known yet.
    pub(crate) fn of(self, whole: Option<f32>) -> Option<f32> {
        match self {
            Self::Px(v) => Some(v),
            Self::Part(p) => whole.map(|w| w * p),
        }
    }
}

impl From<Pixels> for DefiniteLength {
    fn from(p: Pixels) -> Self {
        Self::Px(p.0)
    }
}

/// The same, or what comes out of the rest.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Length {
    Definite(DefiniteLength),
    #[default]
    Auto,
}

impl Length {
    pub(crate) fn of(self, whole: Option<f32>) -> Option<f32> {
        match self {
            Self::Definite(l) => l.of(whole),
            Self::Auto => None,
        }
    }
}

impl From<Pixels> for Length {
    fn from(p: Pixels) -> Self {
        Self::Definite(p.into())
    }
}
impl From<DefiniteLength> for Length {
    fn from(l: DefiniteLength) -> Self {
        Self::Definite(l)
    }
}

/// A part of what is around: 0.5 is half of it.
pub const fn relative(part: f32) -> DefiniteLength {
    DefiniteLength::Part(part)
}
pub const fn auto() -> Length {
    Length::Auto
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Point<T> {
    pub x: T,
    pub y: T,
}

pub const fn point<T>(x: T, y: T) -> Point<T> {
    Point { x, y }
}

impl<T: Add<Output = T>> Add for Point<T> {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        point(self.x + o.x, self.y + o.y)
    }
}
impl<T: Sub<Output = T>> Sub for Point<T> {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        point(self.x - o.x, self.y - o.y)
    }
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Size<T> {
    pub width: T,
    pub height: T,
}

pub const fn size<T>(width: T, height: T) -> Size<T> {
    Size { width, height }
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Bounds<T> {
    pub origin: Point<T>,
    pub size: Size<T>,
}

impl Bounds<Pixels> {
    pub const fn new(origin: Point<Pixels>, size: Size<Pixels>) -> Self {
        Self { origin, size }
    }
    /// Around a point.
    pub fn centered_at(p: Point<Pixels>, size: Size<Pixels>) -> Self {
        Self { origin: point(p.x - size.width / 2.0, p.y - size.height / 2.0), size }
    }

    pub fn left(&self) -> Pixels {
        self.origin.x
    }
    pub fn right(&self) -> Pixels {
        self.origin.x + self.size.width
    }
    pub fn top(&self) -> Pixels {
        self.origin.y
    }
    pub fn bottom(&self) -> Pixels {
        self.origin.y + self.size.height
    }
    pub fn center(&self) -> Point<Pixels> {
        point(self.origin.x + self.size.width / 2.0, self.origin.y + self.size.height / 2.0)
    }
    pub fn bottom_right(&self) -> Point<Pixels> {
        point(self.right(), self.bottom())
    }
    pub fn bottom_left(&self) -> Point<Pixels> {
        point(self.left(), self.bottom())
    }
    pub fn top_right(&self) -> Point<Pixels> {
        point(self.right(), self.top())
    }
    pub fn contains(&self, p: &Point<Pixels>) -> bool {
        p.x >= self.left() && p.x < self.right() && p.y >= self.top() && p.y < self.bottom()
    }

    pub(crate) fn of([x, y, w, h]: [f32; 4]) -> Self {
        Self { origin: point(px(x), px(y)), size: size(px(w), px(h)) }
    }
    pub(crate) fn sides(&self) -> [f32; 4] {
        [self.origin.x.0, self.origin.y.0, self.size.width.0, self.size.height.0]
    }
}

/// What two areas (x, y, width, height) share; nothing has no size.
pub(crate) fn shared(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let (x0, y0) = (a[0].max(b[0]), a[1].max(b[1]));
    let (x1, y1) = ((a[0] + a[2]).min(b[0] + b[2]), (a[1] + a[3]).min(b[1] + b[3]));
    [x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0)]
}

pub(crate) fn holds([x, y, w, h]: [f32; 4], at: [f32; 2]) -> bool {
    at[0] >= x && at[0] < x + w && at[1] >= y && at[1] < y + h
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Edges<T> {
    pub top: T,
    pub right: T,
    pub bottom: T,
    pub left: T,
}

impl<T: Clone> Edges<T> {
    pub fn all(v: T) -> Self {
        Self { top: v.clone(), right: v.clone(), bottom: v.clone(), left: v }
    }
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Corners<T> {
    pub top_left: T,
    pub top_right: T,
    pub bottom_right: T,
    pub bottom_left: T,
}

impl<T: Clone> Corners<T> {
    pub fn all(v: T) -> Self {
        Self { top_left: v.clone(), top_right: v.clone(), bottom_right: v.clone(), bottom_left: v }
    }
}
impl From<Pixels> for Corners<Pixels> {
    fn from(v: Pixels) -> Self {
        Self::all(v)
    }
}

/// Part of a whole turn.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Percentage(pub f32);

pub const fn percentage(part: f32) -> Percentage {
    Percentage(part)
}
