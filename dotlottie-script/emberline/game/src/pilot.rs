//! Who plays when nobody does.

use crate::{
    course::Course,
    geo::p,
    physics::Physics,
    runner::{best_jump, Runner, State, Wish},
};

#[derive(Default)]
pub struct Pilot;

impl Pilot {
    /// What it does in this step, as it sees fit.
    pub fn play(&self, runner: &Runner, course: &Course, physics: &Physics) -> Wish {
        let mut wish = Wish::default();
        let feet = runner.feet;
        match runner.state {
            State::Air => {
                // Where there is time for it, over once.
                wish.jump = runner.lands_in() > 0.72;
            }
            State::Run | State::Land | State::Duck => {
                if let Some(([left, right, _, foot], _)) = course.next_solid(feet.x - 0.2) {
                    let far = left - feet.x;
                    if foot < feet.y - 0.5 {
                        wish.duck = far < 1.5 && right > feet.x - 0.3;
                        wish.roll = far < 1.2 && far > 0.9;
                    } else if far > 0.0 && far < 3.0 {
                        // As late as it can be done well.
                        let along = p(runner.speed.x * 0.08, 0.0);
                        let is_well = |at| best_jump(course, physics, at, runner.speed.x).is_some();
                        wish.jump = far < 0.9 || is_well(feet) && (far < 1.5 || !is_well(feet + along));
                    }
                }
                if let Some(edge) = course.next_edge(feet.x) {
                    wish.jump |= edge - feet.x < 0.45;
                }
            }
            _ => {}
        }

        wish
    }
}
