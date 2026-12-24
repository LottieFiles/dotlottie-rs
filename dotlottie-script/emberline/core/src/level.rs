//! The roofs, and what is on them. In metres: x is ahead and y is down.

/// What a roof is a picture of. Its top is flat, and is where y is 0 for what stands on it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(usize)]
pub enum House {
    Loft,
    Brick,
    Terrace,
    Tower,
    Works,
}

pub const HOUSES: [House; 5] = [House::Loft, House::Brick, House::Terrace, House::Tower, House::Works];

impl House {
    pub const fn width(self) -> f32 {
        match self {
            Self::Loft => 18.0,
            Self::Brick => 14.0,
            Self::Terrace => 20.0,
            Self::Tower => 11.0,
            Self::Works => 19.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Thing {
    /// To jump over, or to land on.
    Cooler,
    Chimney,
    Skylight,
    /// To duck under.
    Pipe,
    /// Crates, so many side by side and on top of each other.
    Crates(u8, u8),
    /// A pane that stands in the way, and breaks.
    Pane,
    /// Cloth on a line.
    Sheets(u8),
    /// A string of lanterns, so many metres long. They are lit by running below them.
    Lanterns(f32),
    /// One that has to be jumped for.
    High(f32),
    /// One over the street, to the next roof.
    Over,
    /// Only to look at.
    Tank,
    Mast,
    Hut,
    /// Where the birds are.
    Birds,
    /// The end of a level.
    Beacon,
}

impl Thing {
    /// The box that is in the way: its width, how high its foot is and how high its top.
    pub const fn solid(self) -> Option<[f32; 3]> {
        match self {
            Self::Cooler => Some([1.5, 0.0, 0.95]),
            Self::Chimney => Some([0.8, 0.0, 1.25]),
            Self::Skylight => Some([2.4, 0.0, 0.62]),
            Self::Pipe => Some([1.7, 1.22, 2.6]),
            _ => None,
        }
    }
}

pub struct Piece {
    pub house: House,
    /// How far it is from the one before, and how much lower.
    pub gap: f32,
    pub drop: f32,
    /// Whether planks on ropes lead to it.
    pub bridge: bool,
    pub things: &'static [(f32, Thing)],
}

const fn piece(house: House, gap: f32, drop: f32, things: &'static [(f32, Thing)]) -> Piece {
    Piece { house, gap, drop, bridge: false, things }
}

const fn bridge(house: House, gap: f32, drop: f32, things: &'static [(f32, Thing)]) -> Piece {
    Piece { house, gap, drop, bridge: true, things }
}

/// The rows of houses behind, from the farthest: its name, how wide it is until it begins anew,
/// and how high its houses are, all in metres.
pub const ROWS: [(&str, f32, [f32; 2]); 3] =
    [("far", 330.0, [14.0, 44.0]), ("middle", 150.0, [6.0, 20.0]), ("near", 64.0, [2.5, 7.0])];

/// How high the picture of a row is above its foot, and how far it goes below.
pub const fn row_size(wide: f32, high: f32) -> [f32; 2] {
    [high * 1.1 + 13.0 * wide / 64.0, 2.0 * wide / 64.0]
}

/// When it is, and so what all looks like.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Hour {
    Dusk,
    Night,
    Dawn,
}

pub struct Level {
    pub name: &'static str,
    pub hour: Hour,
    /// Metres in a second.
    pub fast: f32,
    /// How much of the light goes in a second.
    pub drain: f32,
    /// A kind of house is not seen again until two others were, as there is one picture of each.
    pub pieces: &'static [Piece],
}

/// What is seen behind the last roof of a level.
pub const BEYOND: [Piece; 2] = [piece(House::Brick, 4.0, 0.7, &[(4.0, Thing::Mast)]), piece(House::Loft, 3.6, -0.4, &[(5.0, Thing::Tank)])];

use House::{Brick, Loft, Terrace, Tower, Works};
use Thing::{Beacon, Birds, Chimney, Cooler, Crates, High, Hut, Lanterns, Mast, Over, Pane, Pipe, Sheets, Skylight, Tank};

pub const LEVELS: [Level; 9] = [
    Level {
        name: "First Light",
        hour: Hour::Dusk,
        fast: 5.9,
        drain: 0.052,
        pieces: &[
            piece(Terrace, 0.0, 0.0, &[(9.0, Lanterns(7.0))]),
            piece(Brick, 2.4, 0.2, &[(4.5, Lanterns(5.5)), (12.0, Mast)]),
            piece(Loft, 2.8, 0.5, &[(4.0, Birds), (8.5, Lanterns(7.0))]),
            piece(Tower, 3.0, -0.2, &[(3.5, Lanterns(4.5))]),
            piece(Works, 3.2, 0.4, &[(3.0, Hut), (9.0, Lanterns(7.0))]),
            piece(Terrace, 3.2, -0.4, &[(3.5, Lanterns(6.0)), (12.5, Cooler)]),
            piece(Brick, 3.4, 0.6, &[(5.0, Lanterns(6.0))]),
            piece(Loft, 3.6, 0.3, &[(8.5, Skylight), (11.5, Lanterns(5.0))]),
            piece(Works, 3.4, -0.3, &[(4.0, Birds), (9.5, Cooler), (15.0, Mast)]),
            piece(Tower, 3.8, 0.8, &[(4.0, Lanterns(4.5))]),
            piece(Terrace, 3.4, -0.3, &[(5.0, Tank), (13.0, Beacon)]),
        ],
    },
    Level {
        name: "Chimney Row",
        hour: Hour::Dusk,
        fast: 6.2,
        drain: 0.030,
        pieces: &[
            piece(Works, 0.0, 0.0, &[(10.5, Chimney), (12.0, Lanterns(5.0))]),
            piece(Loft, 2.8, 0.3, &[(6.5, Cooler), (12.5, Crates(2, 3))]),
            piece(Terrace, 3.2, -0.4, &[(3.5, Lanterns(5.0)), (12.0, Skylight)]),
            piece(Tower, 3.2, 0.5, &[(3.5, Lanterns(4.5))]),
            piece(Brick, 3.4, -0.3, &[(2.5, Hut), (7.5, Chimney)]),
            piece(Loft, 3.6, 1.2, &[(2.0, Mast), (6.0, High(6.0))]),
            piece(Works, 3.4, -0.6, &[(6.0, Cooler), (12.5, Cooler)]),
            piece(Terrace, 3.8, 0.4, &[(6.0, Crates(3, 4)), (8.0, Lanterns(6.0)), (17.0, Tank)]),
            piece(Brick, 3.6, -0.4, &[(5.0, High(5.0))]),
            piece(Tower, 3.2, 0.6, &[(5.5, Chimney)]),
            piece(Loft, 4.0, 0.9, &[(3.0, Birds), (7.0, Skylight), (10.0, Lanterns(5.0))]),
            piece(Works, 3.4, -0.5, &[(3.0, Lanterns(5.0)), (12.0, Chimney)]),
            piece(Terrace, 3.8, 0.5, &[(5.0, Hut), (13.0, Beacon)]),
        ],
    },
    Level {
        name: "Under the Ducts",
        hour: Hour::Dusk,
        fast: 6.5,
        drain: 0.040,
        pieces: &[
            piece(Loft, 0.0, 0.0, &[(5.5, Lanterns(5.0)), (13.0, Pipe)]),
            piece(Brick, 3.0, 0.4, &[(7.5, Pipe)]),
            piece(Works, 3.4, -0.4, &[(3.5, Lanterns(6.0)), (12.5, Pipe)]),
            piece(Terrace, 3.6, 0.6, &[(6.0, Cooler), (7.5, Lanterns(4.5)), (13.5, Pipe)]),
            piece(Tower, 3.4, -0.3, &[(4.0, Lanterns(4.5))]),
            piece(Loft, 4.0, 1.4, &[(6.5, Pipe), (9.5, High(5.5))]),
            piece(Brick, 3.6, -0.6, &[(6.0, Crates(2, 3)), (8.0, Lanterns(4.0))]),
            piece(Works, 3.8, 0.3, &[(6.0, Pipe), (12.5, Chimney)]),
            piece(Terrace, 4.2, 0.9, &[(4.0, Sheets(3)), (8.5, Lanterns(4.5)), (14.0, Pipe)]),
            piece(Tower, 3.4, -0.5, &[(5.5, Cooler), (9.9, Over)]),
            piece(Loft, 4.2, 1.0, &[(4.0, Lanterns(6.0)), (13.0, Pipe)]),
            piece(Brick, 3.6, -0.4, &[(4.5, High(5.5))]),
            piece(Works, 4.0, 0.4, &[(6.0, Pipe), (13.0, Pipe)]),
            piece(Terrace, 3.8, -0.3, &[(5.0, Tank), (13.0, Beacon)]),
        ],
    },
    Level {
        name: "The Long Street",
        hour: Hour::Night,
        fast: 6.8,
        drain: 0.058,
        pieces: &[
            piece(Terrace, 0.0, 0.0, &[(6.5, Lanterns(6.0)), (18.8, Over)]),
            piece(Works, 5.2, 0.6, &[(4.5, Lanterns(5.0)), (12.5, Cooler)]),
            piece(Loft, 5.4, 1.2, &[(5.5, High(6.0)), (16.8, Over)]),
            piece(Tower, 5.8, 1.0, &[(3.0, Birds), (9.9, Over)]),
            piece(Brick, 5.0, -0.2, &[(4.5, Lanterns(5.0))]),
            piece(Terrace, 5.2, 0.4, &[(8.0, Pipe), (11.0, High(5.0)), (18.8, Over)]),
            piece(Works, 6.0, 1.4, &[(3.0, Hut), (9.0, Crates(3, 4))]),
            piece(Loft, 4.8, -0.5, &[(8.0, Skylight), (16.8, Over)]),
            piece(Tower, 6.0, 1.6, &[(4.0, Lanterns(4.0))]),
            piece(Brick, 4.6, -0.6, &[(7.0, Chimney), (12.8, Over)]),
            piece(Terrace, 6.2, 1.8, &[(6.0, High(6.0)), (15.0, Pipe)]),
            piece(Works, 5.2, -0.3, &[(4.0, Lanterns(6.0)), (17.8, Over)]),
            piece(Loft, 6.4, 2.0, &[(5.0, Tank), (10.5, Cooler)]),
            piece(Tower, 5.0, -0.4, &[(9.9, Over)]),
            piece(Terrace, 5.8, 1.2, &[(5.0, Tank), (13.0, Beacon)]),
        ],
    },
    Level {
        name: "Rope and Plank",
        hour: Hour::Night,
        fast: 7.0,
        drain: 0.048,
        pieces: &[
            piece(Brick, 0.0, 0.0, &[(5.5, Lanterns(5.0))]),
            bridge(Loft, 8.0, 0.2, &[(4.5, Sheets(3)), (12.0, Cooler)]),
            piece(Works, 4.2, 0.5, &[(3.5, Lanterns(6.0)), (13.0, Pipe), (17.8, Over)]),
            bridge(Terrace, 9.0, -0.4, &[(4.5, Sheets(2)), (10.0, High(6.0))]),
            piece(Tower, 5.0, 1.2, &[(9.9, Over)]),
            piece(Brick, 5.4, 0.8, &[(6.5, Pipe), (8.0, Lanterns(4.5)), (12.8, Over)]),
            bridge(Loft, 10.0, 0.3, &[(7.0, Chimney), (9.0, Lanterns(6.0)), (16.8, Over)]),
            piece(Works, 6.0, 1.6, &[(6.0, Sheets(4)), (13.0, Lanterns(4.0))]),
            bridge(Terrace, 7.5, -0.6, &[(4.0, Lanterns(5.0)), (12.5, Crates(3, 4))]),
            piece(Tower, 4.4, -0.3, &[(5.5, Cooler)]),
            bridge(Brick, 8.5, 0.6, &[(4.5, Lanterns(5.0))]),
            piece(Loft, 5.2, 1.0, &[(6.0, Pipe), (7.2, Lanterns(4.5)), (12.8, Skylight)]),
            bridge(Works, 9.0, 0.2, &[(4.0, Sheets(3)), (10.0, High(5.0)), (17.8, Over)]),
            piece(Terrace, 5.8, 1.2, &[(5.0, Hut), (13.0, Beacon)]),
        ],
    },
    Level {
        name: "Down the Steps",
        hour: Hour::Night,
        fast: 7.2,
        drain: 0.053,
        pieces: &[
            piece(Works, 0.0, 0.0, &[(6.0, Lanterns(5.0)), (17.8, Over)]),
            piece(Terrace, 4.6, 3.0, &[(3.0, Tank), (8.0, Lanterns(6.0))]),
            piece(Loft, 5.0, 2.8, &[(11.0, Pipe)]),
            piece(Tower, 4.6, -0.6, &[(9.9, Over)]),
            piece(Brick, 5.4, 3.4, &[(7.5, Lanterns(4.5))]),
            piece(Works, 4.2, -0.9, &[(7.0, Chimney), (10.0, High(5.0))]),
            piece(Terrace, 5.6, 3.2, &[(3.5, Birds), (12.0, Cooler)]),
            piece(Loft, 4.4, -0.8, &[(6.5, Crates(3, 4)), (9.0, Lanterns(4.5)), (16.8, Over)]),
            piece(Tower, 5.8, 3.6, &[(6.0, Mast)]),
            piece(Brick, 4.2, -0.7, &[(4.5, Lanterns(5.0))]),
            piece(Works, 5.8, 3.8, &[(3.0, Hut), (12.0, Pipe)]),
            piece(Terrace, 4.6, -1.0, &[(6.0, High(6.0)), (18.8, Over)]),
            piece(Loft, 6.2, 4.0, &[(12.0, Skylight)]),
            piece(Tower, 4.4, -0.8, &[(9.9, Over)]),
            piece(Brick, 5.6, 3.0, &[(8.0, Lanterns(4.0))]),
            piece(Terrace, 4.6, -0.6, &[(5.0, Tank), (13.0, Beacon)]),
        ],
    },
    Level {
        name: "Glass",
        hour: Hour::Dawn,
        fast: 7.4,
        drain: 0.049,
        pieces: &[
            piece(Loft, 0.0, 0.0, &[(9.0, Pane), (10.5, Lanterns(5.0))]),
            piece(Terrace, 4.8, 0.4, &[(7.0, Skylight), (13.5, Pane), (18.8, Over)]),
            piece(Brick, 5.0, 1.0, &[(3.0, Birds), (7.5, Pipe)]),
            piece(Works, 5.2, -0.5, &[(5.0, Pane), (6.5, Lanterns(4.5)), (12.5, Cooler)]),
            piece(Tower, 5.0, 0.8, &[(5.5, Pane), (9.9, Over)]),
            piece(Loft, 6.0, 1.6, &[(5.0, High(5.0)), (13.0, Pane)]),
            bridge(Terrace, 8.5, -0.3, &[(6.5, Pipe), (8.0, Lanterns(4.5)), (13.5, Skylight)]),
            piece(Brick, 5.4, 2.6, &[(9.5, Pane), (12.8, Over)]),
            piece(Works, 4.8, -0.6, &[(3.5, Lanterns(5.0)), (12.0, Chimney)]),
            piece(Tower, 5.2, 0.5, &[(5.5, Pane), (9.9, Over)]),
            piece(Loft, 6.2, 1.8, &[(7.5, Pipe), (13.5, Pane)]),
            piece(Terrace, 5.0, -0.6, &[(6.0, Cooler), (9.0, High(6.0))]),
            piece(Brick, 5.6, 1.4, &[(7.0, Pane), (12.8, Over)]),
            piece(Works, 6.2, 1.2, &[(4.5, Lanterns(5.0)), (13.0, Pipe)]),
            piece(Tower, 5.0, -0.4, &[(5.5, Pane)]),
            piece(Terrace, 5.6, 1.2, &[(5.0, Hut), (13.0, Beacon)]),
        ],
    },
    Level {
        name: "The Narrow Hours",
        hour: Hour::Dawn,
        fast: 7.7,
        drain: 0.061,
        pieces: &[
            piece(Terrace, 0.0, 0.0, &[(6.5, Lanterns(6.0)), (18.8, Over)]),
            piece(Tower, 5.0, 0.5, &[(9.9, Over)]),
            piece(Brick, 5.6, 1.0, &[(4.0, Lanterns(4.5))]),
            piece(Works, 5.0, -0.6, &[(6.5, Cooler), (13.0, Pipe)]),
            piece(Tower, 5.6, 1.2, &[(9.9, Over)]),
            piece(Brick, 5.2, -0.4, &[(4.5, High(5.0))]),
            piece(Loft, 5.8, 1.8, &[(6.0, Pane), (12.0, Chimney)]),
            piece(Tower, 4.8, -0.8, &[(9.9, Over)]),
            piece(Brick, 6.0, 2.8, &[(8.0, Lanterns(4.0))]),
            piece(Terrace, 4.6, -0.7, &[(6.5, Pipe), (8.0, Lanterns(4.5)), (13.5, Cooler)]),
            piece(Tower, 6.0, 1.4, &[(3.5, Lanterns(4.5))]),
            piece(Brick, 5.0, -0.6, &[(7.0, Chimney), (12.8, Over)]),
            piece(Works, 6.4, 2.0, &[(4.5, Lanterns(5.0)), (13.0, Skylight)]),
            piece(Tower, 5.2, -0.5, &[(9.9, Over)]),
            piece(Brick, 6.2, 1.6, &[(7.0, Pipe)]),
            piece(Loft, 5.0, -0.6, &[(4.0, High(6.0)), (14.0, Pane)]),
            piece(Tower, 6.2, 2.2, &[(9.9, Over)]),
            piece(Terrace, 5.4, -0.5, &[(5.0, Tank), (13.0, Beacon)]),
        ],
    },
    Level {
        name: "The Last Lamp",
        hour: Hour::Dawn,
        fast: 8.2,
        drain: 0.072,
        pieces: &[
            piece(Works, 0.0, 0.0, &[(6.0, Lanterns(5.0)), (13.0, Chimney)]),
            bridge(Loft, 9.0, -0.2, &[(4.5, Sheets(2)), (8.0, Lanterns(4.0)), (12.5, Pipe)]),
            piece(Tower, 6.0, 1.6, &[(4.0, Lanterns(4.0)), (9.9, Over)]),
            piece(Terrace, 5.4, -0.6, &[(6.5, Cooler), (12.0, Pane), (18.8, Over)]),
            piece(Brick, 6.6, 3.0, &[(8.0, Lanterns(4.5))]),
            piece(Works, 5.0, -0.9, &[(6.0, Pipe), (7.5, Lanterns(4.5)), (13.0, Skylight)]),
            piece(Loft, 6.2, 1.8, &[(5.5, Pane), (7.5, High(6.0)), (16.8, Over)]),
            piece(Tower, 6.6, 2.0, &[(4.0, Birds)]),
            piece(Terrace, 5.0, -0.8, &[(6.0, Crates(3, 4)), (8.0, Lanterns(4.5)), (14.5, Pipe)]),
            bridge(Brick, 10.0, 0.4, &[(4.5, Lanterns(5.0)), (12.8, Over)]),
            piece(Works, 6.8, 3.6, &[(6.0, Lanterns(5.0)), (12.5, Cooler)]),
            piece(Loft, 5.0, -0.8, &[(5.0, Pane), (6.0, Lanterns(4.5)), (12.0, Chimney)]),
            piece(Tower, 6.4, 1.6, &[(9.9, Over)]),
            piece(Terrace, 6.0, -0.4, &[(7.0, Pipe), (10.5, High(5.0)), (18.8, Over)]),
            piece(Brick, 6.6, 2.4, &[(8.0, Pane), (12.8, Over)]),
            piece(Works, 6.4, 1.0, &[(3.5, Lanterns(5.0)), (12.5, Skylight)]),
            piece(Loft, 5.6, -0.5, &[(7.0, Pipe), (13.5, Crates(2, 3))]),
            piece(Tower, 6.4, 2.6, &[(9.9, Over)]),
            piece(Terrace, 5.6, -0.5, &[(5.0, Hut), (13.0, Beacon)]),
        ],
    },
];
