use std::cell::RefCell;

wit_bindgen::generate!({ path: "../../../wit", world: "script" });

use dotlottie::script::{
    gpu::{Blend, Format, Material, Mesh, Shader, Surface},
    scene::{self, Kind, Node},
    shape,
    system::log,
    types::{Point, Rect, Size},
};
use exports::dotlottie::script::lifecycle::Guest;

const SIDE: u32 = 16;
const BLUE: u32 = 0x0000_FFFF;
const GREEN: u32 = 0x00FF_00FF;
const CORNERS: [f32; 6] = [-1.0, -1.0, 3.0, -1.0, -1.0, 3.0];

thread_local! {
    static SWAP: RefCell<Option<Swap>> = const { RefCell::new(None) };
    static PORTRAIT: RefCell<Option<(Portrait, u32)>> = const { RefCell::new(None) };
    static PULSE: RefCell<Option<Pulse>> = const { RefCell::new(None) };
}

struct Pulse {
    surface: Surface,
    material: Material,
    mesh: Mesh,
    frame: u32,
}

struct Swap {
    kept: Node,
    other: Option<Node>,
    frame: u32,
}

impl Swap {
    fn next(&mut self) {
        self.frame += 1;
        let color = [BLUE, GREEN][self.frame as usize % 2];
        let surface = Surface::new(2048, 2048, Format::Color);
        surface.clear(color);
        surface.show(&self.kept);
        if let Some(other) = self.other.replace(show(&surface, 1)) {
            other.detach();
        }
    }
}

fn material(name: &str) -> Material {
    Material::new(&Shader::load(name).expect("the GPU has the shader"))
}

fn show(surface: &Surface, column: u32) -> Node {
    let node = Node::new(Kind::Picture);
    surface.show(&node);
    let x = (SIDE * column) as f32;
    node.set_position(Point { x, y: 0.0 });
    scene::root().add(&node);

    node
}

fn surface(column: u32, color: u32) -> Surface {
    let surface = Surface::new(SIDE, SIDE, Format::Color);
    surface.clear(color);
    show(&surface, column);

    surface
}

fn square(column: u32, color: u32) -> Node {
    let node = Node::new(Kind::Shape);
    let (x, side) = ((SIDE * column) as f32, SIDE as f32);
    let whole = Rect {
        x,
        y: 0.0,
        width: side,
        height: side,
    };
    shape::rect(&node, whole, 0.0);
    shape::fill(&node, color);
    scene::root().add(&node);

    node
}

fn fill() {
    surface(0, BLUE).fill(&material("red.wgsl"));
    surface(1, BLUE);

    let more = material("more.wgsl");
    let read = surface(2, 0x0000_00FF);
    more.set_surface(0, &read);
    for nth in 0..1100 {
        let red = if nth < 100 { 1.0 / 255.0 } else { 0.0 };
        more.set_values(&[red, 0.0, 0.0, 0.0]);
        read.fill(&more);
    }

    let half = material("half.wgsl");
    for (column, blend) in [(3, Blend::Normal), (4, Blend::Add)] {
        half.set_blend(blend);
        surface(column, BLUE).fill(&half);
    }

    let bright = Surface::new(SIDE, SIDE, Format::Half);
    bright.fill(&material("bright.wgsl"));
    let quarter = material("quarter.wgsl");
    quarter.set_surface(0, &bright);
    surface(5, BLUE).fill(&quarter);

    let pixels: Vec<u8> = (0..SIDE * SIDE)
        .flat_map(|nth| match nth / SIDE {
            0..8 => [255, 0, 0, 255],
            _ => [0, 255, 0, 255],
        })
        .collect();
    surface(6, BLUE).set_pixels(&pixels);

    square(7, BLUE);
    surface(7, 0xFF00_0080);
    square(8, 0x8040_20FF);
    square(8, 0x4080_C0FF).set_blend(scene::Blend::Screen);
}

struct Portrait {
    group: Node,
    dot: Node,
    drawn: Surface,
    shown: Surface,
    swapped: Material,
}

impl Portrait {
    fn new() -> Self {
        let group = Node::new(Kind::Group);
        let dot = square(0, 0xFF00_00FF);
        dot.detach();
        let dot = dot.duplicate();
        dot.set_scale(0.5, 1.0);
        let inner = Node::new(Kind::Picture);
        surface(1, GREEN).show(&inner);
        inner.set_position(Point { x: 8.0, y: 0.0 });
        inner.set_opacity(0.5);
        group.add(&inner);
        group.add(&dot);
        let drawn = Surface::new(SIDE, SIDE, Format::Half);
        let swapped = material("swap.wgsl");
        swapped.set_surface(0, &drawn);
        Self {
            group,
            dot,
            drawn,
            shown: surface(0, BLUE),
            swapped,
        }
    }

    fn next(&self, frame: u32) {
        self.dot.set_position(Point {
            x: (frame % 2) as f32 * 8.0,
            y: 0.0,
        });
        self.drawn.clear(0);
        self.drawn.draw_node(&self.group);
        self.shown.fill(&self.swapped);
    }
}

fn mistakes() {
    let stays = surface(0, GREEN);
    for name in ["no", "entry", "group", "wide", "enable"] {
        let wrong = material(&format!("{name}.wgsl"));
        for _ in 0..3 {
            stays.fill(&wrong);
        }
    }
    surface(1, BLUE).fill(&material("red.wgsl"));
    log(&format!("none {}", Shader::load("none.wgsl").is_none()));
}

fn meshes() {
    let [front, back] = [[0, 1, 2], [0, 2, 1]].map(|indices| Mesh::new(&[2], &CORNERS, &indices));
    let sides = material("sides.wgsl");
    surface(0, BLUE).draw(&front, &sides, 1);
    surface(1, BLUE).draw(&back, &sides, 2);
    sides.set_depth(true);
    for (column, order) in [
        (2, [(&front, 0.5), (&back, 0.75)]),
        (3, [(&front, 0.5), (&back, 0.25)]),
    ] {
        let surface = surface(column, BLUE);
        for (mesh, far) in order {
            sides.set_values(&[far, 0.0, 0.0, 0.0]);
            surface.draw(mesh, &sides, 1);
        }
    }
    PULSE.set(Some(Pulse {
        surface: surface(4, BLUE),
        material: sides,
        mesh: front,
        frame: 0,
    }));
}

fn hoard() {
    let large = || Surface::new(4096, 4096, Format::Half);
    for _ in 0..8 {
        drop([large(), large()]);
    }
    let shown = Surface::new(4096, 4096, Format::Color);
    show(&shown, 0);
    drop(shown);
    let _first = large();
    log("room for one");
    let _second = large();
    log("room for another");
}

struct Shade;

impl Guest for Shade {
    fn init(stage: Size) {
        match stage.height as u32 {
            1 => fill(),
            2 => mistakes(),
            3 => meshes(),
            4 => hoard(),
            6 => {
                let surface = Surface::new(1, 1, Format::Color);
                let kept = show(&surface, 0);
                SWAP.set(Some(Swap {
                    kept,
                    other: None,
                    frame: 0,
                }));
            }
            7 => PORTRAIT.set(Some((Portrait::new(), 0))),
            8 => {
                let square = square(0, GREEN);
                square.detach();
                surface(0, BLUE).draw_node(&square);
            }
            _ => material("red.wgsl").set_values(&[f32::NAN]),
        }
    }

    fn update(_: f32) {
        SWAP.with_borrow_mut(|swap| {
            if let Some(swap) = swap {
                swap.next();
            }
        });
        PORTRAIT.with_borrow_mut(|portrait| {
            if let Some((portrait, frame)) = portrait {
                *frame += 1;
                portrait.next(*frame);
            }
        });
        PULSE.with_borrow_mut(|pulse| {
            let Some(pulse) = pulse else { return };
            pulse.frame += 1;
            let far = 0.25 * pulse.frame as f32;
            pulse.material.set_values(&[far, 0.0, 0.0, 0.0]);
            pulse
                .surface
                .draw(&pulse.mesh, &pulse.material, pulse.frame);
        });
    }
}

export!(Shade);
