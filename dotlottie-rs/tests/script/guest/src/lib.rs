wit_bindgen::generate!({ path: "../../../wit", world: "script" });

use std::cell::RefCell;

use dotlottie::script::{
    scene::{self, Kind, Node},
    shape,
    types::{Point, Rect, Size},
};
use exports::dotlottie::script::lifecycle::Guest;

mod particles;
use particles::Particles;

const fn point(x: f32, y: f32) -> Point {
    Point { x, y }
}

enum Scene {
    Move(Vec<Node>),
    Still(Vec<Node>),
    Idle,
    Endless,
    Particles(Particles, Vec<Node>),
    Recurse(Node),
    Refused(Node),
    Hoard,
    Flood(Node),
    Wild,
    Grow(Node, Vec<Vec<f32>>),
}

struct State {
    scene: Scene,
    time: f32,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn squares(count: usize) -> Vec<Node> {
    let root = scene::root();

    (0..count)
        .map(|nth| {
            let node = Node::new(Kind::Shape);
            let side = Rect {
                x: 0.0,
                y: 0.0,
                width: 6.0,
                height: 6.0,
            };
            shape::rect(&node, side, 0.0);
            shape::fill(&node, 0x3366_CCFF ^ (nth as u32).wrapping_mul(0x9E37_7900));
            node.set_position(point((nth % 100) as f32 * 8.0, (nth / 100) as f32 * 8.0));
            root.add(&node);
            node
        })
        .collect()
}

#[inline(never)]
#[allow(unconditional_recursion)]
fn recurse(node: &Node, verbs: &[u8], points: &[f32], depth: u32) -> u32 {
    shape::set_path(node, verbs, points);
    std::hint::black_box(recurse(node, verbs, points, depth + 1) + depth)
}

fn place(nodes: &[Node], by: f32) {
    for (nth, node) in nodes.iter().enumerate() {
        node.set_position(point(
            (nth % 100) as f32 * 8.0 + by,
            (nth / 100) as f32 * 8.0 + by,
        ));
    }
}

struct Script;

impl Guest for Script {
    fn init(stage: Size) {
        let count = stage.height as usize;
        let scene = match stage.width as u32 {
            1 => Scene::Move(squares(count)),
            2 => Scene::Still(squares(count)),
            3 => {
                squares(count);
                Scene::Idle
            }
            4 => Scene::Endless,
            5 => Scene::Particles(Particles::new(count), squares(count)),
            6 => Scene::Recurse(Node::new(Kind::Shape)),
            7 => Scene::Refused(Node::new(Kind::Shape)),
            8 => Scene::Hoard,
            9 => Scene::Flood(Node::new(Kind::Shape)),
            10 => Scene::Wild,
            11 => Scene::Grow(squares(1).remove(0), Vec::new()),
            other => panic!("there is no scene {other}"),
        };
        STATE.set(Some(State { scene, time: 0.0 }));
    }

    fn update(delta: f32) {
        STATE.with_borrow_mut(|state| {
            let Some(state) = state else {
                return;
            };
            state.time += delta;
            let time = state.time;
            match &mut state.scene {
                Scene::Move(nodes) => place(nodes, time),
                Scene::Still(nodes) => place(nodes, 0.0),
                Scene::Idle => {}
                Scene::Endless => loop {
                    std::hint::black_box(time);
                },
                Scene::Recurse(node) => {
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
