//! The arenas, the teams and the cup.

pub struct Arena {
    pub name: &'static str,
    pub about: &'static str,
    /// The top-down drawing of it, for the radar and the menus.
    pub map: &'static str,
    /// The skyline around it.
    pub sky: &'static str,
    /// How well tyres hold, 1 on grass.
    pub grip: f32,
    /// How lively the ball is.
    pub bounce: f32,
    /// The sky from its top to the horizon.
    pub sky_colors: [u32; 3],
    pub ground: u32,
    /// The floor from the horizon to right before the camera, and how much lighter its bands are.
    pub turf: [u32; 2],
    pub stripe: f32,
    /// What the lamps over the middle make of it.
    pub lamp: (u32, f32),
    pub line: u32,
    pub line_alpha: f32,
    /// How much the lines shine, and what is on the floor is mirrored in it.
    pub shine: f32,
    /// How strong the color of a team is on its part of the floor.
    pub tint: f32,
    pub wall: u32,
    /// What the light does not reach is of this color, and how much at the most.
    pub shade: u32,
    pub contrast: f32,
    pub rail: u32,
    pub boards: [u32; 3],
    /// The steps of the stands, their seats, the stairs between them and the roof.
    pub stands: [u32; 4],
    /// What those wear who are for neither team.
    pub crowd: [u32; 2],
    /// How much the lamps under the roof shine.
    pub flood: f32,
    pub goal_back: u32,
    pub pad: u32,
}

pub const ARENAS: [Arena; 3] = [
    Arena {
        name: "MEADOW PARK",
        about: "Grass. Honest grip, honest bounce.",
        map: "pitch_meadow",
        sky: "sky_meadow",
        grip: 1.0,
        bounce: 1.0,
        sky_colors: [0x2F86DB, 0x74BDF2, 0xD6F0FB],
        ground: 0x26333F,
        turf: [0x7CCB6A, 0x2F8F45],
        stripe: 0.075,
        lamp: (0xF6FFB8, 0.26),
        line: 0xFFFFFF,
        line_alpha: 0.88,
        shine: 0.0,
        tint: 0.3,
        wall: 0xDDE5EC,
        shade: 0x2B3F63,
        contrast: 0.42,
        rail: 0x8E9BA8,
        boards: [0xF5B82E, 0xE5484D, 0x2FB8A6],
        stands: [0x2B3D50, 0x466482, 0x6C87A0, 0x1C2836],
        crowd: [0xF2F5F7, 0xE5484D],
        flood: 0.45,
        goal_back: 0x1B2530,
        pad: 0xFFC53D,
    },
    Arena {
        name: "FROSTBITE RINK",
        about: "Ice. The tyres let go; plan your turns.",
        map: "pitch_frost",
        sky: "sky_frost",
        grip: 0.3,
        bounce: 0.92,
        sky_colors: [0x0B1538, 0x1C3A72, 0x4F86B8],
        ground: 0x14263C,
        turf: [0xF1FAFF, 0x9CCBE6],
        stripe: 0.16,
        lamp: (0xFFFFFF, 0.55),
        line: 0x2A63C9,
        line_alpha: 0.72,
        shine: 0.35,
        tint: 0.26,
        wall: 0xF4FAFF,
        shade: 0x3A6EA5,
        contrast: 0.36,
        rail: 0x86B7DA,
        boards: [0x7FD4FF, 0xFFFFFF, 0x2A63C9],
        stands: [0x16304D, 0x2C5682, 0x5688B5, 0x0D1D33],
        crowd: [0xF4FAFF, 0xFF8FA3],
        flood: 1.0,
        goal_back: 0x0F2238,
        pad: 0xFF9F1C,
    },
    Arena {
        name: "NEON DOME",
        about: "Night. A hot ball that will not sit still.",
        map: "pitch_neon",
        sky: "sky_neon",
        grip: 0.9,
        bounce: 1.22,
        sky_colors: [0x05060F, 0x160F3A, 0x4B1A6B],
        ground: 0x0A0B1E,
        turf: [0x2B2A66, 0x0F1130],
        stripe: 0.035,
        lamp: (0x7A5CFF, 0.34),
        line: 0x4DF3FF,
        line_alpha: 0.95,
        shine: 1.0,
        tint: 0.2,
        wall: 0x2A1E5C,
        shade: 0x06041A,
        contrast: 0.55,
        rail: 0xFF3DF0,
        boards: [0xFF3DF0, 0x4DF3FF, 0xB6FF3D],
        stands: [0x140F33, 0x33277A, 0x5A46B8, 0x0A081C],
        crowd: [0xFF3DF0, 0x4DF3FF],
        flood: 1.0,
        goal_back: 0x0A0B1E,
        pad: 0xB6FF3D,
    },
];

pub struct Team {
    pub name: &'static str,
    pub short: &'static str,
    pub color: u32,
    pub drivers: [&'static str; 3],
    /// Which car each drives.
    pub cars: [usize; 3],
    /// From 0, learning, to 1, ruthless.
    pub skill: f32,
}

/// The colours a player can paint their car.
pub const PAINTS: [(&str, u32); 8] = [
    ("COBALT", 0x2B6CF6),
    ("EMBER", 0xFF7A1A),
    ("LIME", 0x49C25B),
    ("ROSE", 0xF0437A),
    ("VIOLET", 0x9B5DE5),
    ("GOLD", 0xF5C400),
    ("AQUA", 0x19C3D6),
    ("CHALK", 0xE8ECF1),
];

pub const MATES: [&str; 2] = ["JUNO", "PIXEL"];

pub const RIVALS: [Team; 6] = [
    Team {
        name: "ROOKIE ROLLERS",
        short: "ROL",
        color: 0x49C25B,
        drivers: ["DOT", "PIP", "BEAN"],
        cars: [2, 2, 1],
        skill: 0.12,
    },
    Team {
        name: "SUNDAY DRIVERS",
        short: "SUN",
        color: 0xF5C400,
        drivers: ["MOSS", "TILDA", "ARLO"],
        cars: [1, 2, 0],
        skill: 0.34,
    },
    Team {
        name: "EMBER UNITED",
        short: "EMB",
        color: 0xFF7A1A,
        drivers: ["FLINT", "CINDER", "ASH"],
        cars: [0, 0, 1],
        skill: 0.55,
    },
    Team {
        name: "VIOLET VOLTAGE",
        short: "VLT",
        color: 0x9B5DE5,
        drivers: ["ZAP", "OHM", "TESLA"],
        cars: [0, 2, 0],
        skill: 0.72,
    },
    Team {
        name: "ROSE RIOT",
        short: "RIO",
        color: 0xF0437A,
        drivers: ["VEX", "RUE", "THORN"],
        cars: [2, 0, 0],
        skill: 0.86,
    },
    Team {
        name: "APEX MACHINE",
        short: "APX",
        color: 0xE8ECF1,
        drivers: ["ZERO", "PRIME", "NULL"],
        cars: [0, 0, 0],
        skill: 1.0,
    },
];

pub const LEVELS: [(&str, f32); 3] = [("ROOKIE", 0.2), ("PRO", 0.55), ("ALL-STAR", 0.92)];
pub const LENGTHS: [(&str, f32); 3] = [("2 MIN", 120.0), ("3 MIN", 180.0), ("5 MIN", 300.0)];

/// The rounds of the cup: the rival, the arena, the size of the teams.
pub const CUP: [(usize, usize, usize, &str); 4] = [
    (1, 0, 1, "ROUND OF 16"),
    (2, 1, 2, "QUARTER FINAL"),
    (4, 2, 2, "SEMI FINAL"),
    (5, 0, 3, "THE FINAL"),
];

/// A colour far enough from `other` to tell the teams apart.
pub fn clear_of(color: u32, other: u32) -> u32 {
    let far = |a: u32, b: u32| {
        let channel = |shift: u32| ((a >> shift & 255) as i32 - (b >> shift & 255) as i32).abs();
        channel(16) + channel(8) + channel(0)
    };
    if far(color, other) > 150 {
        return color;
    }
    PAINTS
        .iter()
        .map(|&(_, paint)| paint)
        .max_by_key(|&paint| far(paint, other))
        .unwrap_or(color)
}
