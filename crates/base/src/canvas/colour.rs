//! Colours, with and without their opacity in them.

/// `v / 255`, rounded, of two bytes multiplied.
#[inline]
pub(super) fn part(v: u32) -> u32 {
    let v = v + 128;
    (v + (v >> 8)) >> 8
}

/// The same for the four of a pixel: two at a time, each with room for what
/// comes out.
#[inline]
pub(super) fn times(c: [u8; 4], by: u8) -> [u8; 4] {
    const TWO: u32 = 0xff_00ff;
    let times = |two: u32| {
        let v = (two & TWO) * u32::from(by) + 0x80_0080;
        (v + (v >> 8 & TWO)) >> 8 & TWO
    };
    let c = u32::from_ne_bytes(c);
    (times(c) | times(c >> 8) << 8).to_ne_bytes()
}

/// Red, green, blue and how opaque, from 0 to 1.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Color(pub(super) [f32; 4]);

impl Color {
    pub const TRANSPARENT: Self = Self([0.0; 4]);
    pub const BLACK: Self = Self([0.0, 0.0, 0.0, 1.0]);
    pub const WHITE: Self = Self([1.0; 4]);

    /// If they are all from 0 to 1.
    pub fn from_rgba(r: f32, g: f32, b: f32, a: f32) -> Option<Self> {
        [r, g, b, a].iter().all(|v| (0.0..=1.0).contains(v)).then_some(Self([r, g, b, a]))
    }
    pub fn from_rgba8(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self([r, g, b, a].map(|v| f32::from(v) / 255.0))
    }
    pub fn red(&self) -> f32 {
        self.0[0]
    }
    pub fn green(&self) -> f32 {
        self.0[1]
    }
    pub fn blue(&self) -> f32 {
        self.0[2]
    }
    pub fn alpha(&self) -> f32 {
        self.0[3]
    }
    pub fn premultiply(&self) -> PremultipliedColorU8 {
        PremultipliedColorU8(crate::gradient::full(self.0).map(byte))
    }
}

#[inline]
pub(super) fn byte(v: f32) -> u8 {
    (v * 255.0 + 0.5) as u8
}

/// Red, green, blue and how opaque.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct ColorU8(pub [u8; 4]);

/// The same, with the first three multiplied by the last one.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(transparent)]
pub struct PremultipliedColorU8([u8; 4]);

macro_rules! parts {
    ($($t:ty),*) => {$(
        impl $t {
            pub fn red(self) -> u8 {
                self.0[0]
            }
            pub fn green(self) -> u8 {
                self.0[1]
            }
            pub fn blue(self) -> u8 {
                self.0[2]
            }
            pub fn alpha(self) -> u8 {
                self.0[3]
            }
        }
    )*};
}
parts!(ColorU8, PremultipliedColorU8);

impl PremultipliedColorU8 {
    pub const TRANSPARENT: Self = Self([0; 4]);

    /// If none of them is more than how opaque it is.
    pub fn from_rgba(r: u8, g: u8, b: u8, a: u8) -> Option<Self> {
        (r.max(g).max(b) <= a).then_some(Self([r, g, b, a]))
    }

    pub fn demultiply(self) -> ColorU8 {
        let [r, g, b, a] = self.0;
        match a {
            255 => ColorU8(self.0),
            0 => ColorU8::default(),
            _ => {
                let whole = |v: u8| (f32::from(v) * 255.0 / f32::from(a) + 0.5) as u8;
                ColorU8([whole(r), whole(g), whole(b), a])
            }
        }
    }

    /// The pixels that some bytes are.
    pub(super) fn all(bytes: &[u8]) -> &[Self] {
        let of = bytes.as_chunks::<4>().0;
        // SAFETY: it is four bytes and nothing else (`repr(transparent)`).
        unsafe { std::slice::from_raw_parts(of.as_ptr().cast(), of.len()) }
    }
    pub(super) fn all_mut(bytes: &mut [u8]) -> &mut [Self] {
        let of = bytes.as_chunks_mut::<4>().0;
        // SAFETY: as above, and any four bytes are one.
        unsafe { std::slice::from_raw_parts_mut(of.as_mut_ptr().cast(), of.len()) }
    }
}
