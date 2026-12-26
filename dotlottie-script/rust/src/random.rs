/// Numbers that look random, and are the same each time for the same seed, so that what
/// is drawn is too.
#[derive(Clone)]
pub struct Random(u32);

impl Random {
    pub const fn new(seed: u32) -> Self {
        // Of 0 it would only make zeros.
        Self(if seed == 0 { 0x9E37_79B9 } else { seed })
    }

    /// From 0 up to 1, and not 1 itself.
    pub fn unit(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        // As many bits as an f32 has.
        (self.0 >> 8) as f32 / (1 << 24) as f32
    }

    pub fn between(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.unit()
    }
}
