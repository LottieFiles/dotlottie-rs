use alloc::vec::Vec;

const CLOSE: u8 = 0;
const MOVE_TO: u8 = 1;
const LINE_TO: u8 = 2;
const CUBIC_TO: u8 = 3;

/// An outline built in the script and handed to a shape in one call.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Path {
    pub(crate) commands: Vec<u8>,
    pub(crate) points: Vec<f32>,
    last: (f32, f32),
}

impl Path {
    pub const fn new() -> Self {
        Self {
            commands: Vec::new(),
            points: Vec::new(),
            last: (0.0, 0.0),
        }
    }

    /// Empties the path and keeps its memory, for outlines rebuilt every frame.
    pub fn clear(&mut self) -> &mut Self {
        self.commands.clear();
        self.points.clear();
        self.last = (0.0, 0.0);
        self
    }

    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    pub fn move_to(&mut self, x: f32, y: f32) -> &mut Self {
        self.commands.push(MOVE_TO);
        self.points.extend_from_slice(&[x, y]);
        self.last = (x, y);
        self
    }

    pub fn line_to(&mut self, x: f32, y: f32) -> &mut Self {
        self.commands.push(LINE_TO);
        self.points.extend_from_slice(&[x, y]);
        self.last = (x, y);
        self
    }

    pub fn cubic_to(&mut self, c1: (f32, f32), c2: (f32, f32), to: (f32, f32)) -> &mut Self {
        self.commands.push(CUBIC_TO);
        self.points
            .extend_from_slice(&[c1.0, c1.1, c2.0, c2.1, to.0, to.1]);
        self.last = to;
        self
    }

    pub fn quad_to(&mut self, control: (f32, f32), to: (f32, f32)) -> &mut Self {
        let (x0, y0) = self.last;
        let c1 = (
            x0 + (control.0 - x0) * (2.0 / 3.0),
            y0 + (control.1 - y0) * (2.0 / 3.0),
        );
        let c2 = (
            to.0 + (control.0 - to.0) * (2.0 / 3.0),
            to.1 + (control.1 - to.1) * (2.0 / 3.0),
        );
        self.cubic_to(c1, c2, to)
    }

    pub fn close(&mut self) -> &mut Self {
        self.commands.push(CLOSE);
        self
    }

    /// A closed outline through `points`.
    pub fn polygon(&mut self, points: &[(f32, f32)]) -> &mut Self {
        self.polyline(points);
        if !points.is_empty() {
            self.close();
        }
        self
    }

    /// An open line through `points`.
    pub fn polyline(&mut self, points: &[(f32, f32)]) -> &mut Self {
        for (index, &(x, y)) in points.iter().enumerate() {
            if index == 0 {
                self.move_to(x, y);
            } else {
                self.line_to(x, y);
            }
        }
        self
    }
}
