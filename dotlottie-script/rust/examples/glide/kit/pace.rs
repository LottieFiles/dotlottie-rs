//! How long each frame takes to move on, for motion to look even.

/// Farther than this part from the usual, a frame did not come at another time but at another pace.
const NEAR: f32 = 0.35;
/// The part of what is off that each frame makes up for.
const PART: f32 = 0.1;

/// A screen shows its frames evenly, but a player is told of them a little early or late. Moved on
/// by just what it is told, things that go at one speed tremble.
#[derive(Default)]
pub struct Pace {
    /// Seconds from one frame that the screen shows to the next.
    usual: f32,
    /// Seconds that passed and are not made up for yet.
    owed: f32,
    /// Frames of the screen that the last one took.
    took: f32,
    /// Seconds of frames that did not come evenly, less those that did.
    uneven: f32,
}

impl Pace {
    /// How far to move on where a player says that so many seconds passed.
    pub fn even(&mut self, passed: f32) -> f32 {
        let before = self.took;
        self.took = (passed / self.usual).round().max(1.0);
        let one = passed / self.took;
        if (one - self.usual).abs() < self.usual * NEAR {
            self.usual += (one - self.usual) * PART;
        } else {
            (self.usual, self.owed, self.took) = (passed, 0.0, 1.0);
        }
        let is_uneven = self.took != before;
        self.uneven = (self.uneven + if is_uneven { passed } else { -passed }).max(-0.5);

        let even = self.usual * self.took;
        self.owed += passed - even;
        let more = self.owed * PART;
        self.owed -= more;

        (even + more).max(0.0)
    }

    /// Whether frames kept coming unevenly for some time. It is asked again only after as long.
    pub fn is_uneven(&mut self) -> bool {
        let is_uneven = self.uneven > 0.6;
        if is_uneven {
            self.uneven = 0.0;
        }

        is_uneven
    }
}
