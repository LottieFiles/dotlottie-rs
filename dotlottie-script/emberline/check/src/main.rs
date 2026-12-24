//! Plays the levels without drawing them, and says how that went:
//!
//!     emberline-check               all levels, by the pilot, by newcomers and by wild ones
//!     emberline-check 4 --all       one level by the pilot, with all that is told
//!     emberline-check 4 --human 7   one by that newcomer, or --wild 7
//!     emberline-check --tune        how many newcomers get there, by how fast the light goes

#![allow(dead_code)]

#[path = "../../game/src/course.rs"]
mod course;
#[path = "../../game/src/figure.rs"]
mod figure;
#[path = "../../game/src/geo.rs"]
mod geo;
mod human;
#[path = "../../game/src/light.rs"]
mod light;
#[path = "../../game/src/physics.rs"]
mod physics;
#[path = "../../game/src/pilot.rs"]
mod pilot;
#[path = "../../game/src/runner.rs"]
mod runner;

use emberline_core::level::{Level, Thing, LEVELS};
use figure::{At, POINTS};
use geo::p;
use runner::{State, Told, Wish};

enum Player {
    Pilot(pilot::Pilot),
    /// Plays for the first time.
    Human(human::Human),
    /// Presses anything at any time.
    Wild { dice: u32, ducks: f32 },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum End {
    Beacon,
    Fell,
    Dark,
    Stuck,
}

struct Went {
    end: End,
    at: String,
    seconds: f32,
    lit: usize,
    /// How many lanterns there were up to where it ended.
    all: usize,
    stumbles: u32,
    grabs: u32,
    flips: u32,
    /// The least light there was.
    least: f32,
    /// The worst jerk of a point, in metres a second from step to step, and the longest shin.
    jerk: f32,
    shin: f32,
}

fn play(level: &'static Level, drain: f32, mut player: Player, tells: bool) -> Went {
    let mut physics = physics::Physics::new();
    let mut course = course::Course::new(level, 0);
    course.build(-20.0, 30.0, &mut physics);
    let mut runner = runner::Runner::new(p(2.4, 0.0));
    runner.fast = level.fast;
    let mut light = light::Light::new(drain);
    let end = course.end();
    let mut went = Went { end: End::Stuck, at: String::new(), seconds: 0.0, lit: 0, all: 0, stumbles: 0, grabs: 0, flips: 0, least: 1.0, jerk: 0.0, shin: 0.0 };
    let mut last = [geo::P::ZERO; POINTS];
    let (mut furthest, mut since) = (0.0_f32, 0.0_f32);
    let mut lamps = std::collections::BTreeMap::new();
    for nth in 0..(240.0 / physics::STEP) as usize {
        let time = nth as f32 * physics::STEP;
        went.seconds = time;
        course.build(runner.feet.x - 24.0, runner.feet.x + 30.0, &mut physics);
        let wish = match &mut player {
            Player::Pilot(pilot) => pilot.play(&runner, &course, &physics),
            Player::Human(human) => human.play(&runner, &course),
            Player::Wild { dice, ducks } => {
                let mut unit = || {
                    *dice ^= *dice << 13;
                    *dice ^= *dice >> 17;
                    *dice ^= *dice << 5;
                    *dice as f32 / u32::MAX as f32
                };
                let (jump, down) = (unit() < 0.022, unit() < 0.008);
                *ducks = if down { 0.6 * unit() } else { *ducks - physics::STEP };

                Wish { jump, duck: *ducks > 0.0, roll: down }
            }
        };
        let state = runner.state;
        runner.step(wish, &course, &mut physics);
        physics.step();
        for lit in course.light(runner.now[At::Chest as usize], runner.now[At::Head as usize], runner.is_flipping()) {
            light.catch(lit.is_whole);
            went.lit += 1;
        }
        for (roof, stood) in course.roofs.iter().flat_map(|roof| roof.things.iter().map(move |stood| (roof, stood))) {
            for lamp in stood.rope.iter().flat_map(|rope| &rope.lamps).filter(|lamp| lamp.at.x < runner.feet.x) {
                lamps.insert((roof.nth, (lamp.at.x * 100.0) as i32), ());
            }
        }
        light.step();
        went.least = went.least.min(light.left);

        assert!(runner.now.iter().all(|point| point.is_sound()), "a point is nowhere at {time}");
        went.shin = went.shin.max((runner.now[6] - runner.now[7]).length());
        for (point, last) in last.iter_mut().enumerate() {
            let speed = (runner.now[point] - runner.before[point]) * (1.0 / physics::STEP);
            if !runner.is_down() && nth > 1 {
                went.jerk = went.jerk.max((speed - *last).length());
            }
            *last = speed;
        }
        let place = |x: f32| course.roofs.iter().find(|roof| roof.right() > x).map_or(String::new(), |roof| format!("roof {} at {:.1}", roof.nth, x - roof.at.x));
        let told = std::mem::take(&mut runner.told);
        if let Player::Human(human) = &mut player {
            let on_ground = !runner.is_flying() && !runner.is_down();
            human.hear(&told, |told| matches!(told, Told::Falls(..) | Told::Lost | Told::Stumbles(_)), runner.feet.x, on_ground);
        }
        for told in told {
            light.hear(&told);
            match told {
                Told::Stumbles(_) => went.stumbles += 1,
                Told::Grabs(_) => went.grabs += 1,
                Told::Flips => went.flips += 1,
                _ => {}
            }
            if tells && !matches!(told, Told::Step(_)) {
                println!("{time:7.2} {told:.1?} from {state:?}, {} v {:.1} light {:.2}", place(runner.feet.x), runner.speed.x, light.left);
            }
        }
        if runner.feet.x > furthest + 0.5 {
            (furthest, since) = (runner.feet.x, time);
        }
        let over = if runner.is_down() {
            Some(End::Fell)
        } else if light.is_out() {
            Some(End::Dark)
        } else if runner.feet.x > end - 3.4 {
            Some(End::Beacon)
        } else {
            (time - since > 6.0).then_some(End::Stuck)
        };
        if let Some(over) = over {
            (went.end, went.at) = (over, place(runner.feet.x));
            break;
        }
    }
    went.all = lamps.len();
    if went.end == End::Beacon {
        assert_eq!(went.all, course.lamps(), "lanterns of {}", level.name);
    }

    went
}

/// What cannot be right, whoever plays.
fn read(level: &Level) {
    for (nth, piece) in level.pieces.iter().enumerate() {
        for before in level.pieces[nth.saturating_sub(2)..nth].iter() {
            assert!(before.house != piece.house, "{}: roof {nth} is seen with another {:?}", level.name, piece.house);
        }
        let mut solids: Vec<_> = piece.things.iter().filter_map(|(x, thing)| thing.solid().map(|[wide, ..]| [x - wide * 0.5, x + wide * 0.5])).collect();
        solids.push([piece.house.width(); 2]);
        let mut from = 0.0;
        for [left, right] in solids {
            let far = (left - from) / level.fast;
            if far < 0.55 {
                println!("{}: only {far:.2} s to {left:.1} on roof {nth}", level.name);
            }
            from = right;
        }
    }
    let ends = level.pieces.iter().filter(|piece| piece.things.iter().any(|(_, thing)| *thing == Thing::Beacon)).count();
    assert!(ends == 1, "{} has {ends} beacons", level.name);
}

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let after = |name: &str| args.iter().skip_while(|word| *word != name).nth(1).and_then(|word| word.parse::<u32>().ok());
    let wild = |seed: u32| Player::Wild { dice: seed.wrapping_mul(2_654_435_761) | 1, ducks: 0.0 };
    if let Some(nth) = args.first().and_then(|word| word.parse::<usize>().ok()) {
        let player = after("--human").map(|seed| Player::Human(human::Human::new(seed, nth - 1))).or_else(|| after("--wild").map(wild));
        let went = play(&LEVELS[nth - 1], LEVELS[nth - 1].drain, player.unwrap_or_else(|| Player::Pilot(pilot::Pilot)), args.iter().any(|word| word == "--all"));
        println!("{:?} at {} after {:.1} s, {} of {} lanterns, least light {:.2}", went.end, went.at, went.seconds, went.lit, went.all, went.least);
        return;
    }

    let tunes = args.iter().any(|word| word == "--tune");
    let next = std::sync::atomic::AtomicUsize::new(0);
    let lines: Vec<_> = LEVELS.iter().map(|_| std::sync::Mutex::new(String::new())).collect();
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| loop {
                let nth = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(level) = LEVELS.get(nth) else { break };
                *lines[nth].lock().expect("one at a time") = if tunes { tune(nth, level) } else { tell(nth, level) };
            });
        }
    });
    LEVELS.iter().for_each(read);
    for line in lines {
        println!("{}", line.into_inner().expect("it is done"));
    }
}

fn tell(nth: usize, level: &'static Level) -> String {
    const PEOPLE: u32 = 40;

    let best = play(level, level.drain, Player::Pilot(pilot::Pilot), false);
    let mut text = format!(
        "{} {:16} pilot: {:?} {} {:.0} s, {}/{} lit, {} flips, {} stumbles, {} grabs, least {:.2}, jerk {:.0}, shin {:.2}\n",
        nth + 1, level.name, best.end, best.at, best.seconds, best.lit, best.all, best.flips, best.stumbles, best.grabs, best.least, best.jerk, best.shin
    );
    let people: Vec<_> = (1..=PEOPLE).map(|seed| play(level, level.drain, Player::Human(human::Human::new(seed, nth)), false)).collect();
    let count = |end: End| people.iter().filter(|went| went.end == end).count();
    let mean = |of: &dyn Fn(&Went) -> f32| people.iter().map(of).sum::<f32>() / PEOPLE as f32;
    let mut ends: Vec<_> = people.iter().filter(|went| went.end != End::Beacon).map(|went| went.at.split(" at").next().unwrap_or("").replace("roof ", "")).collect();
    ends.sort();
    text += &format!(
        "    newcomers: {:.0}% there, {} fell, {} in the dark, {} stuck; {:.0}% lit, {:.1} stumbles, {:.1} grabs, least {:.2}; ended on {}\n",
        100.0 * count(End::Beacon) as f32 / PEOPLE as f32,
        count(End::Fell),
        count(End::Dark),
        count(End::Stuck),
        100.0 * mean(&|went| went.lit as f32 / went.all.max(1) as f32),
        mean(&|went| went.stumbles as f32),
        mean(&|went| went.grabs as f32),
        mean(&|went| went.least),
        ends.join(" ")
    );
    let wild: Vec<_> = (1..=12).map(|seed| play(level, level.drain, Player::Wild { dice: u32::wrapping_mul(seed, 2_654_435_761) | 1, ducks: 0.0 }, false)).collect();
    let of = |end: End| wild.iter().filter(|went| went.end == end).count();
    text += &format!("    wild: {} there, {} fell, {} in the dark, {} stuck; shin {:.2}", of(End::Beacon), of(End::Fell), of(End::Dark), of(End::Stuck), wild.iter().map(|went| went.shin).fold(0.0, f32::max));

    text
}

fn tune(nth: usize, level: &'static Level) -> String {
    let mut text = format!("{} {:16}", nth + 1, level.name);
    for step in 0..10 {
        let drain = 0.020 + 0.005 * step as f32;
        let people: Vec<_> = (1..=30).map(|seed| play(level, drain, Player::Human(human::Human::new(seed, nth)), false)).collect();
        let share = |end: End| 100 * people.iter().filter(|went| went.end == end).count() / people.len();
        let least = people.iter().map(|went| went.least).sum::<f32>() / people.len() as f32;
        text += &format!(" | {:.3}: {}% dark {} ({least:.2})", drain, share(End::Beacon), share(End::Dark));
    }

    text
}
