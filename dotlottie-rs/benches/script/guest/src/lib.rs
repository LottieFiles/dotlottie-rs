//! Small scenes that each load one part of the player. The stage says which:
//! its width is the scene, its height how many things are in it.

wit_bindgen::generate!({ path: "../../../wit", world: "script" });

use std::cell::RefCell;

use dotlottie::script::{
    audio::{Playback, Sound},
    device,
    paint::{Gradient, GradientStop, Spread},
    scene::{self, Blend, Kind, Mask, Node},
    shape::{self, Cap, FillRule, Join},
    types::{Affine, Point, Rect, Size},
};
use dotlottie_script::{NumberInput, NumbersInput};
use exports::dotlottie::script::lifecycle::Guest;

mod others;
mod particles;
use others::{Other, OTHERS};
use particles::Particles;

const fn point(x: f32, y: f32) -> Point {
    Point { x, y }
}

const fn size(width: f32, height: f32) -> Size {
    Size { width, height }
}

const fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

enum Scene {
    /// Moves every node, by its position.
    Move(Vec<Node>),
    /// The same by the SDK.
    Sdk(Vec<dotlottie_script::Shape>),
    /// Moves every node, by a matrix.
    Transform(Vec<Node>),
    /// Sets every node where it already is.
    Still(Vec<Node>),
    /// Makes nodes and lets go of them.
    Churn(usize),
    /// Integrates particles and draws none of them.
    Math(Particles),
    /// Gives every shape a new path, in one call.
    Path(Vec<Node>),
    /// Gives every shape a new rectangle and colour.
    Rect(Vec<Node>),
    /// Does nothing.
    Idle,
    /// Never returns.
    Endless,
    /// Integrates particles and moves a node with each.
    Particles(Particles, Vec<Node>),
    /// Calls itself without end, and the player each time.
    Recurse(Node),
    /// Passes a number that is not one, and goes on.
    Refused(Node),
    /// Makes nodes without end.
    Hoard,
    /// Grows its memory, and gives a shape a path from the new part.
    Grow(Node, Vec<Vec<f32>>),
    /// Gives a shape paths longer than a tape, without end.
    Flood(Node),
    /// Reads far outside its memory.
    Wild,
    /// Moves every node, in no order the player could foresee.
    Scattered(Vec<Node>),
    /// Has every shape do one thing, or a few that belong together.
    Each(Each, Vec<Node>, Vec<Gradient>),
    /// The same of what takes more than one node.
    Place(Place, Vec<Trio>),
    /// Asks which shape is at a place in the first row, and moves one by the answer.
    Pick(Vec<Node>),
    /// Has every node that is no shape do one thing.
    Other(Other, Vec<Node>, Vec<Gradient>),
    /// Goes through all that happened, and puts a node where the last of it was.
    Events(Node),
    /// Reads the first event, as many times.
    EventAt(usize),
    /// Asks what the canvas shows, as many times.
    Viewport(usize),
    /// Has the SDK keep what is held, and moves a node by that.
    Held(Node),
    /// Plays a sound as many times.
    Play(Sound, usize),
    /// Sets the volume of what plays, one after the other, as many times.
    Volume(Vec<Playback>, usize),
    /// Asks how far it is, as many times.
    Position(Vec<Playback>, usize),
    /// Has as many sounds play on.
    Sounding,
    /// Reads or writes numbers that the app shares, as many times.
    Input(Vec<NumberInput>, usize),
    InputOwn(Vec<f32>, usize),
    InputSet(Vec<NumberInput>, usize),
    /// Moves a node by each.
    Dashboard(Vec<(NumberInput, Node)>),
    /// Draws a line through each list that has changed.
    Charts(Vec<(NumbersInput, Node)>, Vec<u8>, Vec<f32>),
    /// The same of its own.
    ChartsOwn(Vec<(Vec<f32>, Node)>, Vec<u8>, Vec<f32>),
    /// All of those in turn.
    Every(Vec<Node>, Vec<Gradient>, Vec<Trio>, Vec<Vec<Node>>),
}

/// What [`Scene::Each`] does. All of it changes what the shape is.
#[derive(Clone, Copy)]
enum Each {
    /// A path of lines, by a call each: nine.
    Outline,
    /// A path of cubics: seven.
    Curve,
    /// Two calls.
    Ellipse,
    Stroke,
    StrokeStyle,
    StrokeFirst,
    FillRule,
    Dash,
    Trim,
    /// Gives a gradient other colours, and the shape that gradient.
    Stops,
    FillGradient,
    StrokeGradient,
    /// Makes a gradient, fills the shape with it and lets go of it: four.
    Gradient,
    /// Moves a gradient no shape is given, and sets its spread.
    GradientTransform,
    /// The same as `Gradient`, of a radial one.
    Radial,
    /// And of a conic one.
    Conic,
    Rotation,
    Scale,
    Pivot,
    Opacity,
    Visible,
    Blend,
    /// Asks where a shape is, and turns it about there.
    Bounds,
    /// Asks whether it is at a place, and shows it if so.
    Contains,
}

/// What [`Scene::Place`] does.
#[derive(Clone, Copy)]
enum Place {
    /// Puts the lower of two shapes over the other.
    Insert,
    /// Gives a shape a clip, or takes it.
    Clip,
    Mask,
    /// Copies a shape, adds that, takes it out and lets go of it: four.
    Copy,
}

const PLACES: [Place; 4] = [Place::Insert, Place::Clip, Place::Mask, Place::Copy];

/// Two shapes in a group, and one in none.
struct Trio {
    group: Node,
    node: Node,
    other: Node,
    cover: Node,
}

impl Place {
    #[inline(always)]
    fn run(self, trio: &Trio, is_odd: bool) {
        let Trio {
            group,
            node,
            other,
            cover,
        } = trio;
        match self {
            Self::Insert if is_odd => group.insert_before(other, node),
            Self::Insert => group.insert_before(node, other),
            Self::Clip => node.set_clip(is_odd.then_some(cover)),
            Self::Mask => node.set_mask(is_odd.then_some(cover), Mask::Alpha),
            Self::Copy => {
                let copy = node.duplicate();
                group.add(&copy);
                copy.detach();
            }
        }
    }
}

const EACH: [Each; 24] = [
    Each::Outline,
    Each::Curve,
    Each::Ellipse,
    Each::Stroke,
    Each::StrokeStyle,
    Each::StrokeFirst,
    Each::FillRule,
    Each::Dash,
    Each::Trim,
    Each::Stops,
    Each::FillGradient,
    Each::StrokeGradient,
    Each::Gradient,
    Each::GradientTransform,
    Each::Radial,
    Each::Conic,
    Each::Rotation,
    Each::Scale,
    Each::Pivot,
    Each::Opacity,
    Each::Visible,
    Each::Blend,
    Each::Bounds,
    Each::Contains,
];

/// From red to blue, with a color between them.
const fn stops(middle: u32) -> [GradientStop; 3] {
    const fn stop(offset: f32, color: u32) -> GradientStop {
        GradientStop { offset, color }
    }

    [
        stop(0.0, 0xFF00_00FF),
        stop(0.5, middle),
        stop(1.0, 0x0000_FFFF),
    ]
}

fn gradient(color: u32) -> Gradient {
    let gradient = Gradient::linear(point(0.0, 0.0), point(6.0, 6.0));
    gradient.set_stops(&stops(color));
    gradient
}

impl Each {
    /// `is_odd` is every other frame.
    #[inline(always)]
    fn run(self, node: &Node, gradients: &[Gradient; 2], time: f32, is_odd: bool) {
        let w = 6.0 + time % 1.0;
        match self {
            Self::Outline => {
                shape::clear(node);
                shape::move_to(node, point(0.0, 0.0));
                for [x, y] in [[3.0, 1.0], [w, 0.0], [w, 3.0], [w, w], [3.0, w], [0.0, w]] {
                    shape::line_to(node, point(x, y));
                }
                shape::close(node);
            }
            Self::Curve => {
                shape::clear(node);
                shape::move_to(node, point(3.0, 0.0));
                shape::cubic_to(node, point(5.0, 0.0), point(w, 1.0), point(w, 3.0));
                shape::cubic_to(node, point(w, 5.0), point(5.0, w), point(3.0, w));
                shape::cubic_to(node, point(1.0, w), point(0.0, 5.0), point(0.0, 3.0));
                shape::cubic_to(node, point(0.0, 1.0), point(1.0, 0.0), point(3.0, 0.0));
                shape::close(node);
            }
            Self::Ellipse => {
                shape::clear(node);
                shape::ellipse(node, point(3.0, 3.0), w, 3.0);
            }
            Self::Stroke => shape::stroke(node, w, 0x3366_CCFF),
            Self::StrokeStyle => {
                let cap = if is_odd { Cap::Round } else { Cap::Butt };
                shape::set_stroke_style(node, cap, Join::Miter, 4.0);
            }
            Self::StrokeFirst => shape::set_stroke_first(node, is_odd),
            Self::FillRule => {
                let rule = if is_odd {
                    FillRule::EvenOdd
                } else {
                    FillRule::NonZero
                };
                shape::set_fill_rule(node, rule);
            }
            Self::Dash => shape::set_dash(node, &[2.0, 1.0], w),
            Self::Trim => shape::set_trim(node, 0.0, w - 6.0, true),
            Self::Stops => {
                let color = 0x0102_0300 * (time * 100.0) as u32 | 0xFF;
                gradients[0].set_stops(&stops(color));
                shape::fill_gradient(node, &gradients[0]);
            }
            Self::FillGradient => shape::fill_gradient(node, &gradients[usize::from(is_odd)]),
            Self::StrokeGradient => {
                shape::stroke_gradient(node, 1.0, &gradients[usize::from(is_odd)]);
            }
            Self::Gradient => shape::fill_gradient(node, &gradient(0x3366_CCFF)),
            Self::Radial => {
                let gradient = Gradient::radial(point(3.0, 3.0), w, point(3.0, 3.0), 0.0);
                gradient.set_stops(&stops(0x3366_CCFF));
                shape::fill_gradient(node, &gradient);
            }
            Self::Conic => {
                let gradient = Gradient::conic(point(3.0, 3.0), w);
                gradient.set_stops(&stops(0x3366_CCFF));
                shape::fill_gradient(node, &gradient);
            }
            Self::Rotation => node.set_rotation(w),
            Self::Scale => node.set_scale(w, 1.0),
            Self::Pivot => node.set_pivot(point(w, 3.0)),
            Self::Opacity => node.set_opacity(if is_odd { 0.5 } else { 0.75 }),
            Self::Visible => node.set_visible(is_odd),
            Self::Blend => node.set_blend(if is_odd { Blend::Screen } else { Blend::Add }),
            // Rounded, as no two players have the last bit of a sine alike.
            Self::Bounds => {
                let at = node.bounds().expect("it has a path");
                node.set_pivot(point(at.x.round(), at.width.round()));
            }
            Self::Contains => node.set_visible(node.contains(Point { x: w, y: 3.0 })),
            Self::GradientTransform => {
                let [a, b, c, d, tx, ty] = [1.0, 0.0, 0.0, 1.0, w, w];
                gradients[0].set_transform(Affine { a, b, c, d, tx, ty });
                let spread = if is_odd { Spread::Repeat } else { Spread::Pad };
                gradients[0].set_spread(spread);
            }
        }
    }
}

fn pick(nodes: &[Node], frame: u32) {
    let x = (frame % 100) as f32 * 8.0 + 3.0;
    let found = scene::pick(Point { x, y: 3.0 }).unwrap_or_default();
    if let Some(last) = nodes.last() {
        last.set_position(point(found as f32, 800.0));
    }
}

/// Two for each of `count` nodes.
fn gradients(count: usize) -> Vec<Gradient> {
    (0..2 * count)
        .map(|nth| gradient(0xFF * (nth as u32 % 2) << 8 | 0xFF))
        .collect()
}

struct State {
    scene: Scene,
    time: f32,
    frame: u32,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn squares(count: usize) -> Vec<Node> {
    let root = scene::root();

    (0..count)
        .map(|nth| {
            let node = Node::new(Kind::Shape);
            shape::rect(&node, rect(0.0, 0.0, 6.0, 6.0), 0.0);
            shape::fill(&node, 0x3366_CCFF ^ (nth as u32).wrapping_mul(0x9E37_7900));
            node.set_position(point((nth % 100) as f32 * 8.0, (nth / 100) as f32 * 8.0));
            root.add(&node);
            node
        })
        .collect()
}

/// A second of a sound.
fn wave() -> Sound {
    let samples: Vec<f32> = (0..44_100).map(|nth| (nth as f32 * 0.06).sin()).collect();
    Sound::from_samples(44_100, false, &samples)
}

fn looping(count: usize) -> Vec<Playback> {
    let sound = wave();
    let playbacks = (0..count).map(|nth| {
        let playback = sound.play(0.0);
        playback.set_looping(true);
        playback.set_speed(1.0 + nth as f32 / 64.0, 0.0);
        playback
    });
    playbacks.collect()
}

fn trios(count: usize) -> Vec<Trio> {
    let root = scene::root();
    let mut nodes = squares(3 * count).into_iter();

    std::iter::from_fn(|| {
        let trio = Trio {
            group: Node::new(Kind::Group),
            node: nodes.next()?,
            other: nodes.next()?,
            cover: nodes.next()?,
        };
        trio.cover.detach();
        trio.group.add(&trio.node);
        trio.group.add(&trio.other);
        root.add(&trio.group);
        Some(trio)
    })
    .collect()
}

/// The same, in an order that is always the same.
fn scattered(mut nodes: Vec<Node>) -> Vec<Node> {
    let mut seed = 0x2545_F491_u32;
    for nth in (1..nodes.len()).rev() {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        nodes.swap(nth, seed as usize % (nth + 1));
    }
    nodes
}

#[inline(never)]
#[allow(unconditional_recursion)]
fn recurse(node: &Node, verbs: &[u8], points: &[f32], depth: u32) -> u32 {
    shape::set_path(node, verbs, points);
    std::hint::black_box(recurse(node, verbs, points, depth + 1) + depth)
}

/// What the bench lists for the script: numbers by the name `n0` and on, lists by `l0`.
fn numbers() -> Vec<NumberInput> {
    let found = (0..200).map(|nth| NumberInput::find(&format!("n{nth}")));
    found.map(Option::unwrap).collect()
}

fn lines() -> Vec<Node> {
    let lines = squares(CHARTS);
    for (nth, line) in lines.iter().enumerate() {
        shape::clear(line);
        shape::stroke(line, 1.0, 0x3366_CCFF);
        line.set_position(point(50.0, nth as f32 * 75.0));
    }
    lines
}

const CHARTS: usize = 10;

/// Fits the values to the chart, and gives a shape the line through them.
fn chart(node: &Node, values: &[f32], verbs: &mut Vec<u8>, points: &mut Vec<f32>) {
    let range = values.iter().fold([f32::MAX, f32::MIN], |[low, high], of| {
        [low.min(*of), high.max(*of)]
    });
    let up = 60.0 / (range[1] - range[0]).max(1e-6);
    let across = 700.0 / values.len() as f32;
    verbs.clear();
    verbs.resize(values.len(), 2);
    verbs[0] = 1;
    points.clear();
    let places = values.iter().enumerate();
    points.extend(places.flat_map(|(nth, of)| [nth as f32 * across, (of - range[0]) * up]));
    shape::set_path(node, verbs, points);
}

struct Script;

impl Guest for Script {
    fn init(stage: Size) {
        let count = stage.height as usize;
        let scene = match stage.width as u32 {
            1 => Scene::Move(squares(count)),
            2 => Scene::Transform(squares(count)),
            3 => Scene::Still(squares(count)),
            4 => Scene::Churn(count),
            5 => Scene::Math(Particles::new(count)),
            6 => Scene::Path(squares(count)),
            7 => Scene::Rect(squares(count)),
            8 => Scene::Idle,
            80 => {
                let shapes: Vec<_> = (0..count).map(|_| dotlottie_script::Shape::new()).collect();
                for shape in &shapes {
                    shape.rect(0.0, 0.0, 6.0, 6.0, 0.0).fill(0x3366_CCFF);
                    dotlottie_script::root().add(shape);
                }
                Scene::Sdk(shapes)
            }
            81 => Scene::Events(squares(1).remove(0)),
            82 => Scene::EventAt(count),
            83 => Scene::Viewport(count),
            84 => Scene::Held(squares(1).remove(0)),
            85 => Scene::Play(wave(), count),
            86 => Scene::Volume(looping(32), count),
            87 => Scene::Position(looping(32), count),
            88 => {
                looping(count);
                Scene::Sounding
            }
            90 => Scene::Input(numbers(), count),
            91 => Scene::InputOwn(vec![1.0; 200], count),
            92 => Scene::InputSet(numbers(), count),
            93 => Scene::Dashboard(numbers().into_iter().zip(squares(200)).collect()),
            94 => {
                let lists = (0..CHARTS).map(|nth| NumbersInput::find(&format!("l{nth}")));
                let lists = lists.map(Option::unwrap).zip(lines()).collect();
                Scene::Charts(lists, Vec::new(), Vec::new())
            }
            95 => {
                let list: Vec<_> = (0..count / CHARTS)
                    .map(|nth| (nth as f32 * 0.1).sin())
                    .collect();
                let lists = lines()
                    .into_iter()
                    .map(|line| (list.clone(), line))
                    .collect();
                Scene::ChartsOwn(lists, Vec::new(), Vec::new())
            }
            9 => Scene::Endless,
            10 => Scene::Particles(Particles::new(count), squares(count)),
            11 => Scene::Recurse(Node::new(Kind::Shape)),
            12 => Scene::Refused(Node::new(Kind::Shape)),
            13 => Scene::Hoard,
            14 => Scene::Grow(squares(1).remove(0), Vec::new()),
            15 => Scene::Flood(Node::new(Kind::Shape)),
            16 => Scene::Wild,
            17 => Scene::Scattered(scattered(squares(count))),
            place @ 42..46 => Scene::Place(PLACES[place as usize - 42], trios(count)),
            46 => Scene::Pick(squares(count)),
            other @ 48.. => {
                let other = OTHERS[other as usize - 48];
                Scene::Other(other, other.nodes(count), gradients(count))
            }
            each => {
                let (nodes, gradients) = (squares(count), gradients(count));
                match EACH.get(each as usize - 18) {
                    Some(&each) => Scene::Each(each, nodes, gradients),
                    None => {
                        let others = OTHERS.map(|other| other.nodes(count / 50));
                        Scene::Every(nodes, gradients, trios(count), others.into())
                    }
                }
            }
        };
        STATE.set(Some(State {
            scene,
            time: 0.0,
            frame: 0,
        }));
    }

    fn update(delta: f32) {
        STATE.with_borrow_mut(|state| {
            let Some(state) = state else {
                return;
            };
            state.time += delta;
            state.frame += 1;
            let (time, is_odd) = (state.time, state.frame % 2 == 1);
            match &mut state.scene {
                Scene::Move(nodes) | Scene::Scattered(nodes) => {
                    for (nth, node) in nodes.iter().enumerate() {
                        node.set_position(point(
                            (nth % 100) as f32 * 8.0 + time,
                            (nth / 100) as f32 * 8.0 + time,
                        ));
                    }
                }
                Scene::Sdk(shapes) => {
                    for (nth, shape) in shapes.iter().enumerate() {
                        shape.set_position(
                            (nth % 100) as f32 * 8.0 + time,
                            (nth / 100) as f32 * 8.0 + time,
                        );
                    }
                }
                Scene::Transform(nodes) => {
                    for (nth, node) in nodes.iter().enumerate() {
                        node.set_transform(Affine {
                            a: 1.0,
                            b: 0.0,
                            c: 0.0,
                            d: 1.0,
                            tx: (nth % 100) as f32 * 8.0 + time,
                            ty: (nth / 100) as f32 * 8.0 + time,
                        });
                    }
                }
                Scene::Still(nodes) => {
                    for (nth, node) in nodes.iter().enumerate() {
                        node.set_position(point(
                            (nth % 100) as f32 * 8.0,
                            (nth / 100) as f32 * 8.0,
                        ));
                    }
                }
                Scene::Churn(count) => {
                    for node in squares(*count) {
                        node.detach();
                    }
                }
                Scene::Math(particles) => {
                    particles.step(delta);
                    std::hint::black_box(particles.is_live());
                }
                Scene::Path(nodes) => {
                    for node in nodes.iter() {
                        let w = 6.0 + time % 1.0;
                        let points = [0.0, 0.0, w, 0.0, w, 3.0, w, w, 3.0, w, 0.0, w, 0.0, 3.0];
                        shape::set_path(node, &[1, 2, 3, 2, 2, 0], &points);
                    }
                }
                Scene::Rect(nodes) => {
                    for node in nodes.iter() {
                        shape::clear(node);
                        shape::rect(node, rect(0.0, 0.0, 6.0 + time % 1.0, 6.0), 0.0);
                        shape::fill(node, 0x3366_CCFF);
                    }
                }
                Scene::Idle => {}
                Scene::Events(node) => {
                    let mut last = None;
                    for nth in 0.. {
                        let Some(event) = device::event_at(nth) else {
                            break;
                        };
                        last = Some([event.position.x, event.position.y]);
                    }
                    if let Some([x, y]) = last {
                        node.set_position(point(x, y));
                    }
                }
                Scene::EventAt(count) => {
                    let mut sum = 0.0;
                    for _ in 0..*count {
                        sum += device::event_at(std::hint::black_box(0))
                            .map_or(0.0, |of| of.position.x);
                    }
                    std::hint::black_box(sum);
                }
                Scene::Viewport(count) => {
                    let mut sum = 0.0;
                    for _ in 0..*count {
                        sum += std::hint::black_box(device::viewport()).width;
                    }
                    std::hint::black_box(sum);
                }
                Scene::Play(sound, count) => {
                    for _ in 0..*count {
                        sound.play(0.0);
                    }
                }
                Scene::Volume(playing, count) => {
                    let volume = time % 1.0;
                    for playback in playing.iter().cycle().take(*count) {
                        playback.set_volume(volume, 0.1);
                    }
                }
                Scene::Position(playing, count) => {
                    let all = playing.iter().cycle().take(*count);
                    std::hint::black_box(all.filter_map(Playback::position).sum::<f32>());
                }
                Scene::Sounding => {}
                Scene::Input(numbers, count) => {
                    let all = numbers.iter().cycle().take(*count);
                    std::hint::black_box(all.map(|of| of.get()).sum::<f32>());
                }
                Scene::InputOwn(numbers, count) => {
                    let all = numbers.iter().cycle().take(*count);
                    // SAFETY: it is a reference.
                    let all = all.map(|of| unsafe { std::ptr::read_volatile(of) });
                    std::hint::black_box(all.sum::<f32>());
                }
                Scene::InputSet(numbers, count) => {
                    for (nth, number) in numbers.iter().cycle().take(*count).enumerate() {
                        number.set(time + nth as f32);
                    }
                }
                Scene::Dashboard(nodes) => {
                    for (nth, (number, node)) in nodes.iter().enumerate() {
                        node.set_position(point(nth as f32, number.get()));
                    }
                }
                Scene::Charts(lists, verbs, points) => {
                    for (list, line) in lists.iter().filter(|(list, _)| list.changed()) {
                        chart(line, &list.get(), verbs, points);
                    }
                }
                Scene::ChartsOwn(lists, verbs, points) => {
                    for (list, line) in lists {
                        list[0] = time % 1.0;
                        chart(line, list, verbs, points);
                    }
                }
                Scene::Held(node) => {
                    use dotlottie_script::{key_down, pointer, Key};

                    dotlottie_script::device::step();
                    let at = pointer();
                    let right = f32::from(u8::from(key_down(Key::Right)));
                    if at.down {
                        node.set_position(point(at.position.x + right, at.position.y));
                    }
                }
                Scene::Endless => loop {
                    std::hint::black_box(time);
                },
                Scene::Recurse(node) => {
                    // So the tape is full, and the player called, every hundred
                    // calls or so: some time as the stack ends.
                    let (mut verbs, points) = ([2; 200], [1.0; 400]);
                    verbs[0] = 1;
                    std::hint::black_box(recurse(node, &verbs, &points, 0));
                }
                Scene::Flood(node) => {
                    let (mut verbs, points) = (vec![2; 40_000], vec![1.0; 80_000]);
                    verbs[0] = 1;
                    loop {
                        shape::set_path(node, &verbs, &points);
                    }
                }
                Scene::Wild => {
                    // SAFETY: there is none, which is what is asked about.
                    unsafe { std::ptr::read_volatile(0xffff_fff0_usize as *const u32) };
                }
                Scene::Refused(node) => {
                    node.set_position(point(f32::NAN, 0.0));
                    loop {
                        shape::set_path(node, &[], &[]);
                    }
                }
                Scene::Hoard => loop {
                    std::mem::forget(Node::new(Kind::Group));
                },
                Scene::Grow(node, kept) => {
                    let side = 10.0 * (kept.len() + 1) as f32;
                    let mut points = vec![0.0; 1 << 18];
                    points[..8].copy_from_slice(&[0.0, 0.0, side, 0.0, side, side, 0.0, side]);
                    shape::set_path(node, &[1, 2, 2, 2, 0], &points[..8]);
                    kept.push(points);
                }
                Scene::Each(each, nodes, gradients) => {
                    for (node, gradients) in nodes.iter().zip(gradients.as_chunks().0) {
                        each.run(node, gradients, time, is_odd);
                    }
                }
                Scene::Other(other, nodes, gradients) => {
                    for (node, gradients) in nodes.iter().zip(gradients.as_chunks().0) {
                        other.run(node, gradients, time, is_odd);
                    }
                }
                Scene::Place(place, trios) => {
                    for trio in trios.iter() {
                        place.run(trio, is_odd);
                    }
                }
                Scene::Pick(nodes) => pick(nodes, state.frame),
                Scene::Every(nodes, gradients, trios, others) => {
                    for (node, gradients) in nodes.iter().zip(gradients.as_chunks().0) {
                        for each in EACH {
                            each.run(node, gradients, time, is_odd);
                        }
                    }
                    for trio in trios.iter() {
                        for place in PLACES {
                            place.run(trio, is_odd);
                        }
                    }
                    pick(nodes, state.frame);
                    for (other, nodes) in OTHERS.into_iter().zip(others) {
                        for (node, gradients) in nodes.iter().zip(gradients.as_chunks().0) {
                            other.run(node, gradients, time, is_odd);
                        }
                    }
                }
                Scene::Particles(particles, nodes) => {
                    particles.step(delta);
                    for (nth, node) in nodes.iter().enumerate() {
                        let [x, y] = particles.at(nth);
                        node.set_position(point(x, y));
                    }
                }
            }
        });
    }
}

export!(Script);
