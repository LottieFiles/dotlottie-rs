//! The colors of an hour, of all that is not a picture.

use emberline_core::level::Hour;

use crate::geo::{p, P};

/// Where a color is in a gradient, and which.
type Stops = [(f32, u32); 4];

pub struct Hue {
    /// What the names of its pictures begin with.
    pub pictures: &'static str,
    /// Where the sun or the moon is in the picture of the sky.
    pub light_at: P,
    /// About it: wide, near, and over all that is before it. The color, and how much of it.
    pub lights: [(u32, u32); 3],
    /// The air between the rows of houses, from the farthest.
    pub fog: [Stops; 3],
    /// The runner: near and far parts, and the light on them.
    pub body: [u32; 4],
    pub cloths: [u32; 4],
    pub hem: u32,
    pub pane: Stops,
    pub shards: [u32; 2],
    /// Poles and frames.
    pub iron: u32,
    /// A bridge: its planks, their edges, and the ropes behind and before.
    pub bridge: [u32; 4],
    pub dust: u32,
    pub mote: u32,
    pub leaf: u32,
    /// The dark, and the smoke at its edge.
    pub dark: [u32; 2],
}

impl Hue {
    pub const fn of(hour: Hour) -> &'static Self {
        match hour {
            Hour::Dusk => &DUSK,
            Hour::Night => &NIGHT,
            Hour::Dawn => &DAWN,
        }
    }
}

const DUSK: Hue = Hue {
    pictures: "",
    light_at: p(0.70, 0.60),
    lights: [(0xFF8A_3AFF, 0x50), (0xFFD9_8AFF, 0x78), (0xFF9A_4AFF, 0x34)],
    fog: [
        [(0.0, 0xFFA0_5A00), (0.55, 0xF694_5A60), (0.8, 0xDC7C_5A90), (1.0, 0xC765_5AB0)],
        [(0.0, 0xFF9A_5A00), (0.55, 0xDD78_5A64), (0.8, 0xAC5C_5898), (1.0, 0x8C4A_58D0)],
        [(0.0, 0xFFA0_6200), (0.45, 0xDE7E_625C), (0.7, 0x9A50_5E80), (1.0, 0x4C2A_50F0)],
    ],
    body: [0x1711_24FF, 0x2A20_3CFF, 0xFFB0_6AFF, 0xC776_5CFF],
    cloths: [0xFBD9_B09E, 0xF0A8_72A0, 0xF8CD_B49E, 0xE588_66A2],
    hem: 0xFFE9_C8C8,
    pane: [(0.0, 0xFFE3_BCA8), (0.4, 0xE8A0_9450), (0.62, 0xFFD2_A690), (1.0, 0x9C6A_8858)],
    shards: [0xE9B8_A2B8, 0xFFF3_DCE8],
    iron: 0x2417_2AFF,
    bridge: [0x9A58_44FF, 0x3A20_2CFF, 0x4A2C_38FF, 0x2417_2AFF],
    dust: 0xE9B4_9AFF,
    mote: 0xFFD9_9A8C,
    leaf: 0x7A35_2EFF,
    dark: [0x0B06_14FF, 0x3A16_40FF],
};

const NIGHT: Hue = Hue {
    pictures: "night-",
    light_at: p(0.78, 0.397),
    lights: [(0x5C93_D0FF, 0x34), (0xC4DC_FFFF, 0x40), (0x6A9A_D8FF, 0x20)],
    fog: [
        [(0.0, 0x6A9C_C400), (0.55, 0x5688_B048), (0.8, 0x4676_9E78), (1.0, 0x3664_8CA0)],
        [(0.0, 0x5486_B000), (0.55, 0x3E6C_9850), (0.8, 0x2A50_7A88), (1.0, 0x1C3A_60C8)],
        [(0.0, 0x5E90_BA00), (0.45, 0x3A66_9048), (0.7, 0x2240_6678), (1.0, 0x0E1C_38F0)],
    ],
    body: [0x0B0E_1CFF, 0x1A25_40FF, 0xBCD6_F6FF, 0x6A8C_B6FF],
    cloths: [0xA9C2_E0A2, 0x7E9C_C8A4, 0xC2D2_E4A0, 0x6C86_B8A6],
    hem: 0xE0EC_FFC8,
    pane: [(0.0, 0xC8DE_FAA0), (0.4, 0x7E9C_C850), (0.62, 0xB4D0_F490), (1.0, 0x4A64_9458)],
    shards: [0xA8C2_E6B8, 0xEAF4_FFE8],
    iron: 0x0C12_22FF,
    bridge: [0x3E44_5EFF, 0x1218_2AFF, 0x2430_4AFF, 0x0C12_22FF],
    dust: 0x8FA8_CCFF,
    mote: 0x9EBC_E68C,
    leaf: 0x2A3A_58FF,
    dark: [0x0304_0AFF, 0x2C22_58FF],
};

const DAWN: Hue = Hue {
    pictures: "dawn-",
    light_at: p(0.70, 0.60),
    lights: [(0xFFC2_78FF, 0x40), (0xFFEE_C0FF, 0x70), (0xFFD0_90FF, 0x2C)],
    fog: [
        [(0.0, 0xFFE0_B400), (0.55, 0xFFD2_A85C), (0.8, 0xF2BE_A488), (1.0, 0xE6B0_9EA8)],
        [(0.0, 0xFFD4_A400), (0.55, 0xF4C0_A25C), (0.8, 0xD8AC_A290), (1.0, 0xB8A0_A6CC)],
        [(0.0, 0xFFD8_A800), (0.45, 0xF0C2_A250), (0.7, 0xBEA4_A87C), (1.0, 0x7484_9CF0)],
    ],
    body: [0x231B_2EFF, 0x3E38_4CFF, 0xFFE4_B8FF, 0xDAA8_90FF],
    cloths: [0xFFF0_DCA8, 0xF4C6_A6A8, 0xEAF0_F4A4, 0xF0AE_96A8],
    hem: 0xFFFA_ECD0,
    pane: [(0.0, 0xF4FA_FFA8), (0.4, 0xB8D2_E450), (0.62, 0xFFF0_DC98), (1.0, 0x88A4_BC58)],
    shards: [0xD8E6_F0B8, 0xFFFC_F4F0],
    iron: 0x3A34_46FF,
    bridge: [0xA887_72FF, 0x5C46_4AFF, 0x6E5C_62FF, 0x3A34_46FF],
    dust: 0xF0D4_BEFF,
    mote: 0xFFF0_CC8C,
    leaf: 0x7A56_3EFF,
    dark: [0x120C_1CFF, 0x4A30_54FF],
};
