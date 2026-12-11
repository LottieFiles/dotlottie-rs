/// A color with straight alpha, as `0xRRGGBBAA`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct Color(pub u32);

impl Color {
    pub const TRANSPARENT: Self = Self(0);
    pub const BLACK: Self = Self(0x0000_00FF);
    pub const WHITE: Self = Self(0xFFFF_FFFF);

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self::rgba(r, g, b, 255)
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self((r as u32) << 24 | (g as u32) << 16 | (b as u32) << 8 | a as u32)
    }

    /// An opaque color from `0xRRGGBB`.
    pub const fn hex(rgb: u32) -> Self {
        Self(rgb << 8 | 0xFF)
    }

    /// From hue in degrees, and saturation and lightness from 0 to 1.
    pub fn hsl(hue: f32, saturation: f32, lightness: f32) -> Self {
        use crate::math::Float;
        let hue = hue.rem_euclid(360.0) / 60.0;
        let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
        let second = chroma * (1.0 - (hue % 2.0 - 1.0).abs());
        let (r, g, b) = match hue as u32 {
            0 => (chroma, second, 0.0),
            1 => (second, chroma, 0.0),
            2 => (0.0, chroma, second),
            3 => (0.0, second, chroma),
            4 => (second, 0.0, chroma),
            _ => (chroma, 0.0, second),
        };
        let base = lightness - chroma / 2.0;
        let byte = |v: f32| ((v + base).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        Self::rgb(byte(r), byte(g), byte(b))
    }

    /// The same color with `alpha` from 0 to 1.
    pub fn alpha(self, alpha: f32) -> Self {
        Self(self.0 & !0xFF | (alpha.clamp(0.0, 1.0) * 255.0 + 0.5) as u32)
    }

    /// The color `t` of the way from `self` to `other`.
    pub fn mix(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let channel = |shift: u32| {
            let a = (self.0 >> shift & 0xFF) as f32;
            let b = (other.0 >> shift & 0xFF) as f32;
            ((a + (b - a) * t + 0.5) as u32) << shift
        };
        Self(channel(24) | channel(16) | channel(8) | channel(0))
    }
}
