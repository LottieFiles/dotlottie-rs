//! The drivers that are not the player.
//!
//! A bot asks of its car only what a player can: throttle, steering, boost,
//! jump and drift. The better ones think more often, aim truer, drive
//! faster and know to jump for a ball or flip into a shot.

use std::f32::consts::PI;

use dotlottie_script::prelude::*;

use crate::v3::{turn_to, v3, V3};
use crate::world::{Controls, World, BALL_R, GOAL_HALF, HALF_LEN, HALF_WID, MAX_DRIVE};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Goes for the ball.
    Attack,
    /// Waits behind the play for what comes loose.
    Support,
    /// Minds the goal.
    Keep,
}

pub struct Bot {
    /// From 0, learning, to 1, ruthless.
    pub skill: f32,
    pub role: Role,
    random: Random,
    target: V3,
    /// Whether the target is the ball, to be driven through, or a place to wait.
    chasing: bool,
    rethink: f32,
    /// How far off its aim is.
    error: V3,
    /// Which side of the goal it shoots for.
    corner: f32,
    stuck: f32,
    backing: f32,
    /// Seconds into a jump it decided on, and whether a flip follows.
    leap: Option<(f32, bool)>,
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

impl Bot {
    pub fn new(skill: f32, seed: u32) -> Self {
        Self {
            skill: skill.clamp(0.0, 1.0),
            role: Role::Attack,
            random: Random::new(seed | 1),
            target: V3::ZERO,
            chasing: true,
            rethink: 0.0,
            error: V3::ZERO,
            corner: 0.0,
            stuck: 0.0,
            backing: 0.0,
            leap: None,
        }
    }

    /// Seconds until the car could be at the ball, roughly.
    pub fn time_to_ball(world: &World, index: usize) -> f32 {
        let car = &world.cars[index];
        if !car.alive() {
            return 99.0;
        }
        let to = (world.ball.pos - car.pos).flat();
        let turn = turn_to(car.heading, to.y.atan2(to.x)).abs();
        let side = if car.team == 0 { 1.0 } else { -1.0 };
        // A car past the ball has to come round it first.
        let past = if (car.pos.x - world.ball.pos.x) * side > 0.0 {
            0.5
        } else {
            0.0
        };
        to.len2() / 700.0 + turn * 0.28 + past
    }

    /// Where to meet the ball and the place behind it to strike from.
    fn strike(&mut self, world: &World, index: usize) -> V3 {
        let car = &world.cars[index];
        let speed = car.vel.len2().max(520.0);
        let mut at = world.ball.pos;
        for _ in 0..3 {
            let time = ((at - car.pos).len2() / speed).min(2.4);
            at = world.ball.ahead(time);
        }
        let own = v3(-car.attacks(), 0.0, 0.0);
        let danger = world.threatens(car.team).is_some() || (at - own).len2() < 430.0;
        let aim = if danger {
            // Anywhere but here: out and to the nearer side.
            let out = (at - own).flat().norm();
            at + out * 900.0 + v3(0.0, at.y.signum() * 300.0, 0.0)
        } else {
            v3(car.attacks(), self.corner * GOAL_HALF * 0.55, 0.0)
        };
        let way = (aim - at).flat().norm();
        let from = (car.pos - at).flat();
        let dist = from.len2();
        if from.dot(way) > -10.0 && dist < 650.0 && !world.untouched() {
            // On the wrong side of it: swing round to come at it from behind.
            let across = v3(-way.y, way.x, 0.0);
            let side = if from.dot(across) >= 0.0 { 1.0 } else { -1.0 };
            return at.flat() - way * 240.0 + across * (side * 175.0);
        }
        let run_up = ((dist - 160.0) * 0.5).clamp(0.0, 170.0);
        at.flat() - way * (BALL_R + 44.0 + run_up) + self.error * (dist / 600.0).min(1.0)
    }

    fn wait_spot(&self, world: &World, index: usize) -> V3 {
        let car = &world.cars[index];
        let ball = world.ball.pos;
        let own = v3(-car.attacks(), 0.0, 0.0);
        match self.role {
            Role::Keep => {
                let inward = car.attacks().signum() * 115.0;
                v3(own.x + inward, (ball.y * 0.4).clamp(-140.0, 140.0), 0.0)
            }
            _ => {
                if car.boost < 28.0 {
                    let near = world
                        .pads
                        .iter()
                        .filter(|pad| pad.empty <= 0.0)
                        .map(|pad| (pad.pos, (pad.pos - car.pos).len2()))
                        .filter(|&(_, far)| far < 520.0)
                        .min_by(|a, b| a.1.total_cmp(&b.1));
                    if let Some((pad, _)) = near {
                        return pad;
                    }
                }
                let back = (own - ball).flat().norm();
                let side = if ball.y > 0.0 { -1.0 } else { 1.0 };
                let spot = ball.flat() + back * 470.0 + v3(0.0, side * 230.0, 0.0);
                v3(
                    spot.x.clamp(-HALF_LEN + 120.0, HALF_LEN - 120.0),
                    spot.y.clamp(-HALF_WID + 110.0, HALF_WID - 110.0),
                    0.0,
                )
            }
        }
    }

    pub fn drive(&mut self, world: &World, index: usize, dt: f32) -> Controls {
        let car = &world.cars[index];
        let mut c = Controls::default();
        if !car.alive() {
            self.leap = None;
            return c;
        }
        let skill = self.skill;
        let ball = world.ball.pos;
        let own = v3(-car.attacks(), 0.0, 0.0);

        self.rethink -= dt;
        if self.rethink <= 0.0 {
            self.rethink = mix(0.45, 0.05, skill) * self.random.range(0.8, 1.2);
            let spread = mix(150.0, 8.0, skill);
            self.error = v3(
                self.random.range(-spread, spread),
                self.random.range(-spread, spread),
                0.0,
            );
            if self.random.unit() < 0.1 {
                self.corner = self.random.range(-1.0, 1.0) * skill;
            }
            let alarm = world.threatens(car.team).is_some_and(|when| when < 2.2)
                || (ball - own).len2() < 480.0;
            self.chasing = match self.role {
                Role::Attack => true,
                Role::Keep => alarm,
                Role::Support => alarm && (ball - car.pos).len2() < 520.0,
            };
            self.target = if self.chasing {
                self.strike(world, index)
            } else {
                self.wait_spot(world, index)
            };
        }

        let to = (self.target - car.pos).flat();
        let dist = to.len2();
        let turn = turn_to(car.heading, to.y.atan2(to.x));
        let speed = car.vel.dot(car.forward());

        if let Some((time, flip)) = self.leap {
            let time = time + dt;
            c.throttle = 1.0;
            c.jump = time < 0.09 || (flip && (0.17..0.26).contains(&time));
            self.leap = (time < 0.34).then_some((time, flip));
            return c;
        }
        if self.backing > 0.0 {
            self.backing -= dt;
            c.throttle = -1.0;
            c.steer = -turn.signum() * 0.9;
            return c;
        }

        if !self.chasing && dist < 95.0 {
            // Arrived: stop and wait.
            c.throttle = if speed > 140.0 { -1.0 } else { 0.0 };
            self.stuck = 0.0;
            return c;
        }
        if !self.chasing && turn.abs() > 2.1 && dist < 300.0 {
            // It is just behind: back up to it.
            c.throttle = -1.0;
            c.steer = -(turn_to(car.heading + PI, to.y.atan2(to.x)) * 2.5).clamp(-1.0, 1.0);
            return c;
        }

        c.steer = (turn * 2.6).clamp(-1.0, 1.0);
        c.throttle = 1.0;
        if turn.abs() > 1.25 && speed > 360.0 {
            c.drift = skill > 0.3;
            if turn.abs() > 1.8 {
                c.throttle = 0.25;
            }
        }
        let cap = MAX_DRIVE * mix(0.62, 1.0, skill);
        if speed > cap {
            c.throttle = 0.0;
        }
        if !self.chasing && dist < 260.0 && speed > 300.0 {
            c.throttle = 0.0;
        }
        let kickoff = world.untouched() && self.role == Role::Attack;
        let far = mix(950.0, 300.0, skill);
        if car.on_ground
            && car.boost > 4.0
            && turn.abs() < 0.2
            && ((skill > 0.22 && dist > far && self.chasing) || (kickoff && skill > 0.35))
        {
            c.boost = true;
        }

        if self.chasing && car.on_ground {
            let gap = (ball - car.pos).flat();
            let near = gap.len2();
            let facing = turn_to(car.heading, gap.y.atan2(gap.x)).abs();
            let closing = speed.max(200.0);
            let when = near / closing;
            if skill > 0.3 && facing < 0.4 && when < 0.42 {
                let then = world.ball.ahead(when);
                if (88.0..178.0).contains(&then.z) {
                    self.leap = Some((0.0, false));
                }
            }
            if self.leap.is_none()
                && skill > 0.5
                && facing < 0.2
                && ball.z < 70.0
                && near < 120.0 + speed * 0.13
                && speed > 330.0
                && self.random.unit() < skill * 0.5
            {
                self.leap = Some((0.0, true));
            }
        }

        if car.on_ground && c.throttle > 0.5 && car.vel.len2() < 45.0 {
            self.stuck += dt;
            if self.stuck > 0.7 {
                self.stuck = 0.0;
                self.backing = 0.65;
            }
        } else {
            self.stuck = 0.0;
        }
        c
    }
}

/// Shares out who goes for the ball and who stays back, team by team.
/// `player` is the car a person drives, if any: its team mates leave it the
/// ball when it is clearly the nearer.
pub fn assign(world: &World, bots: &mut [Option<Bot>], player: Option<usize>) {
    for team in 0..2u8 {
        let mut ranked: Vec<(usize, f32)> = (0..world.cars.len())
            .filter(|&index| world.cars[index].team == team && bots[index].is_some())
            .map(|index| (index, Bot::time_to_ball(world, index)))
            .collect();
        if ranked.is_empty() {
            continue;
        }
        ranked.sort_by(|a, b| a.1.total_cmp(&b.1));
        let mine = player.filter(|&index| world.cars[index].team == team);
        let yields = mine.is_some_and(|index| {
            Bot::time_to_ball(world, index) < ranked[0].1 * 0.75
        });
        let own_x = if team == 0 { -HALF_LEN } else { HALF_LEN };
        let keeper = if ranked.len() + usize::from(mine.is_some()) >= 2 {
            ranked
                .iter()
                .skip(usize::from(!yields))
                .min_by(|a, b| {
                    let far = |index: usize| (world.cars[index].pos.x - own_x).abs();
                    far(a.0).total_cmp(&far(b.0))
                })
                .map(|&(index, _)| index)
        } else {
            None
        };
        for (place, &(index, _)) in ranked.iter().enumerate() {
            let role = if place == 0 && !yields {
                Role::Attack
            } else if Some(index) == keeper {
                Role::Keep
            } else {
                Role::Support
            };
            if let Some(bot) = &mut bots[index] {
                bot.role = role;
            }
        }
    }
}
