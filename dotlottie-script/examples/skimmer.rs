//! A 2.5D game: fly a skimmer down an endless valley road. Drag to steer,
//! gather the lights, take the boost arrows, stay clear of blocks and mines.
//!
//! The road is a ring of segments drawn in perspective, with curves, hills and
//! everything beside it generated as you go. It fits any canvas.
//!
//! The application receives `score:<n>` when a run ends, and may send `pause`
//! and `resume`.

use dotlottie_script::prelude::*;
use std::collections::VecDeque;

/// Length of a road segment, in world units.
const SEG: f32 = 220.0;
/// Segments drawn ahead of the camera.
const DRAW: usize = 72;
const RING: usize = 128;
/// Half the width of the road.
const ROAD: f32 = 480.0;
const CAM_H: f32 = 1050.0;
const NEAR: f32 = 40.0;
/// How far ahead of the camera the skimmer flies, in segments.
const PLAYER_N: f32 = 2.4;
/// What is drawn past the edges, so a shaken camera shows no gaps.
const MARGIN: f32 = 36.0;
const LANES: [f32; 3] = [-0.64, 0.0, 0.64];
/// Segments a color zone lasts, and how many of them blend into the next.
const ZONE: u32 = 420;
const BLEND: u32 = 80;
const NONE: u16 = u16::MAX;
const ZONES: [&str; 4] = ["DUSK", "MIDNIGHT", "DAWN", "AURORA"];
/// Seconds the music lasts before it is played again.
const MUSIC: f32 = 7.7419;

/// The sounds of the file; none where the player has no audio.
struct Sounds {
    light: Option<Sound>,
    boost: Option<Sound>,
    crash: Option<Sound>,
    close: Option<Sound>,
    start: Option<Sound>,
    over: Option<Sound>,
    music: Option<Sound>,
}

/// How loud everything is, under whatever each sound asks for.
const LOUDNESS: f32 = 0.3;

fn play(sound: Option<Sound>, volume: f32, rate: f32) {
    if let Some(sound) = sound {
        sound.play_with(volume * LOUDNESS, rate);
    }
}

#[derive(Clone, Copy)]
struct Palette {
    sky: [Color; 3],
    sun: [Color; 2],
    hills: [Color; 3],
    ground: [Color; 2],
    road: [Color; 2],
    rumble: [Color; 2],
    lane: Color,
    edge: Color,
    stars: f32,
}

const PALETTES: [Palette; 4] = [
    Palette {
        sky: [
            Color::hex(0x1B1145),
            Color::hex(0x8B2F8F),
            Color::hex(0xFF8A5B),
        ],
        sun: [Color::hex(0xFFF0A0), Color::hex(0xFF3D81)],
        hills: [
            Color::hex(0x6B2F8E),
            Color::hex(0x43206F),
            Color::hex(0x26124B),
        ],
        ground: [Color::hex(0x1A0F3A), Color::hex(0x23154D)],
        road: [Color::hex(0x15122B), Color::hex(0x1C1838)],
        rumble: [Color::hex(0xFF3D81), Color::hex(0x2F2160)],
        lane: Color::hex(0xFFD9F0),
        edge: Color::hex(0x4DF3FF),
        stars: 0.45,
    },
    Palette {
        sky: [
            Color::hex(0x030617),
            Color::hex(0x0B1E4F),
            Color::hex(0x2A6FD6),
        ],
        sun: [Color::hex(0xFFFFFF), Color::hex(0x9AD7FF)],
        hills: [
            Color::hex(0x1B3A80),
            Color::hex(0x10265C),
            Color::hex(0x08153A),
        ],
        ground: [Color::hex(0x040B22), Color::hex(0x081535)],
        road: [Color::hex(0x0A0F24), Color::hex(0x0F1733)],
        rumble: [Color::hex(0x19E3FF), Color::hex(0x122A5E)],
        lane: Color::hex(0xBFEFFF),
        edge: Color::hex(0xFF4FD8),
        stars: 1.0,
    },
    Palette {
        sky: [
            Color::hex(0x2B5C8A),
            Color::hex(0xF2A07B),
            Color::hex(0xFFE3A3),
        ],
        sun: [Color::hex(0xFFFFFF), Color::hex(0xFFB347)],
        hills: [
            Color::hex(0x9A78B4),
            Color::hex(0x66519A),
            Color::hex(0x3F3570),
        ],
        ground: [Color::hex(0x2A2550), Color::hex(0x342D62)],
        road: [Color::hex(0x24213F), Color::hex(0x2C294B)],
        rumble: [Color::hex(0xFFB347), Color::hex(0x4A3F7A)],
        lane: Color::hex(0xFFF3D6),
        edge: Color::hex(0x5CFFB1),
        stars: 0.0,
    },
    Palette {
        sky: [
            Color::hex(0x04121C),
            Color::hex(0x0E5E5A),
            Color::hex(0x7CFFCB),
        ],
        sun: [Color::hex(0xEAFFF5), Color::hex(0x28E0A0)],
        hills: [
            Color::hex(0x1C7C74),
            Color::hex(0x125650),
            Color::hex(0x0A3534),
        ],
        ground: [Color::hex(0x052024), Color::hex(0x082B30)],
        road: [Color::hex(0x081A20), Color::hex(0x0C242B)],
        rumble: [Color::hex(0xB6FF3C), Color::hex(0x0E4A45)],
        lane: Color::hex(0xE8FFF3),
        edge: Color::hex(0xFFE14D),
        stars: 0.8,
    },
];

fn blend(a: &Palette, b: &Palette, t: f32) -> Palette {
    let pair = |x: [Color; 2], y: [Color; 2]| [x[0].mix(y[0], t), x[1].mix(y[1], t)];
    let triple =
        |x: [Color; 3], y: [Color; 3]| [x[0].mix(y[0], t), x[1].mix(y[1], t), x[2].mix(y[2], t)];
    Palette {
        sky: triple(a.sky, b.sky),
        sun: pair(a.sun, b.sun),
        hills: triple(a.hills, b.hills),
        ground: pair(a.ground, b.ground),
        road: pair(a.road, b.road),
        rumble: pair(a.rumble, b.rumble),
        lane: a.lane.mix(b.lane, t),
        edge: a.edge.mix(b.edge, t),
        stars: a.stars + (b.stars - a.stars) * t,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Spire = 0,
    Pylon,
    Gate,
    Block,
    Mine,
    Light,
    Arrow,
}

/// How many of each kind can be on the road at once. Arrows are painted on
/// the road and need no node.
const POOLS: [usize; 6] = [30, 24, 3, 12, 4, 18];
/// How far each kind reaches to the side and up, in world units.
const REACH: [(f32, f32); 6] = [
    (210.0, 900.0),
    (380.0, 950.0),
    (740.0, 1700.0),
    (320.0, 330.0),
    (110.0, 300.0),
    (110.0, 260.0),
];
/// Sprites nearer than this are larger than the canvas and cost the most to
/// draw for the least to see.
const LARGEST: f32 = 2.4;

#[derive(Clone, Copy)]
struct Object {
    segment: u32,
    lateral: f32,
    kind: Kind,
    slot: u16,
    phase: f32,
    /// Between the skimmer and the camera.
    near: bool,
    gone: bool,
    shown: bool,
    faded: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Title,
    Flying,
    Over,
}

#[derive(Clone, Copy, Default)]
struct Spark {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    life: f32,
    span: f32,
}

#[derive(Clone, Copy, Default)]
struct Popup {
    x: f32,
    y: f32,
    life: f32,
}

fn polygon(points: &[(f32, f32)]) -> Shape {
    let mut path = Path::new();
    path.polygon(points);
    Shape::new().path(&path)
}

fn quad(path: &mut Path, l1: f32, r1: f32, y1: f32, l2: f32, r2: f32, y2: f32) {
    path.move_to(l1, y1)
        .line_to(r1, y1)
        .line_to(r2, y2)
        .line_to(l2, y2)
        .close();
}

fn halo(center: (f32, f32), radius: f32, core: Color, color: Color, strength: f32) -> Shape {
    Shape::new()
        .circle(center.0, center.1, radius)
        .fill_gradient(
            &Gradient::radial(center, radius)
                .stop(0.0, core.alpha(strength))
                .stop(0.3, color.alpha(strength * 0.55))
                .stop(1.0, color.alpha(0.0)),
        )
}

const DARK: Color = Color::hex(0x15122B);
const ACCENTS: [Color; 4] = [
    Color::hex(0x4DF3FF),
    Color::hex(0xFF4FD8),
    Color::hex(0xB6FF3C),
    Color::hex(0xFFB347),
];

fn spire(accent: Color) -> Group {
    let body = polygon(&[
        (-95.0, 0.0),
        (-55.0, -610.0),
        (15.0, -900.0),
        (75.0, -560.0),
        (110.0, 0.0),
    ])
    .fill_gradient(
        &Gradient::linear((0.0, 0.0), (0.0, -900.0))
            .stop(0.0, Color::hex(0x141230))
            .stop(0.7, Color::hex(0x2E2A66))
            .stop(1.0, accent),
    );
    let facet = polygon(&[(15.0, -900.0), (75.0, -560.0), (110.0, 0.0), (40.0, 0.0)])
        .fill(Color::WHITE.alpha(0.12));
    let shard = polygon(&[(90.0, 0.0), (150.0, -330.0), (205.0, 0.0)]).fill(Color::hex(0x211D4A));
    Group::new().add(shard).add(body).add(facet)
}

/// A lamp reaching toward +x.
fn pylon(accent: Color) -> Group {
    let pool = Shape::new()
        .ellipse(170.0, 0.0, 200.0, 26.0)
        .fill(accent.alpha(0.16));
    let pole = Shape::new()
        .rect(-12.0, -760.0, 24.0, 760.0, 6.0)
        .fill(Color::hex(0x1C1A3C));
    let arm = polygon(&[
        (-12.0, -760.0),
        (200.0, -805.0),
        (200.0, -780.0),
        (12.0, -728.0),
    ])
    .fill(Color::hex(0x282553));
    let lamp = Shape::new()
        .rect(120.0, -800.0, 92.0, 20.0, 8.0)
        .fill(accent);
    let glow = halo((166.0, -775.0), 170.0, Color::WHITE, accent, 0.8);
    Group::new()
        .add(pool)
        .add(pole)
        .add(arm)
        .add(lamp)
        .add(glow)
}

fn gate(accent: Color) -> Group {
    let legs = Shape::new()
        .rect(-700.0, -1560.0, 120.0, 1560.0, 12.0)
        .rect(580.0, -1560.0, 120.0, 1560.0, 12.0)
        .fill(Color::hex(0x1A1838));
    let beam = Shape::new()
        .rect(-730.0, -1700.0, 1460.0, 150.0, 26.0)
        .fill(Color::hex(0x221F49));
    let strip = Shape::new()
        .rect(-640.0, -1642.0, 1280.0, 34.0, 17.0)
        .fill(accent);
    Group::new().add(legs).add(beam).add(strip)
}

fn block() -> Group {
    let red = Color::hex(0xFF4B5C);
    let legs = Shape::new()
        .rect(-120.0, -44.0, 36.0, 44.0, 4.0)
        .rect(84.0, -44.0, 36.0, 44.0, 4.0)
        .fill(DARK);
    let body = Shape::new()
        .rect(-140.0, -178.0, 280.0, 140.0, 18.0)
        .fill_gradient(
            &Gradient::linear((0.0, -178.0), (0.0, -38.0))
                .stop(0.0, Color::hex(0x3A2E58))
                .stop(1.0, Color::hex(0x191530)),
        )
        .stroke(8.0, red);
    let sign = polygon(&[(0.0, -160.0), (54.0, -62.0), (-54.0, -62.0)]).fill(Color::hex(0xFFD23F));
    let glow = halo((0.0, -110.0), 210.0, red, red, 0.45);
    Group::new().add(legs).add(glow).add(body).add(sign)
}

fn mine() -> Group {
    let red = Color::hex(0xFF3B6B);
    let shadow = Shape::new()
        .ellipse(0.0, 0.0, 84.0, 14.0)
        .fill(Color::BLACK.alpha(0.35));
    let mut spikes = Vec::new();
    for index in 0..16 {
        let angle = index as f32 * core::f32::consts::TAU / 16.0;
        let radius = if index % 2 == 0 { 104.0 } else { 58.0 };
        spikes.push((angle.cos() * radius, -190.0 + angle.sin() * radius));
    }
    let star = polygon(&spikes).fill(Color::hex(0x1E1936)).stroke(6.0, red);
    let core = Shape::new()
        .circle(0.0, -190.0, 50.0)
        .fill(Color::hex(0x120F24));
    let eye = halo((0.0, -190.0), 64.0, Color::WHITE, red, 1.0);
    Group::new().add(shadow).add(star).add(core).add(eye)
}

fn light() -> Group {
    let gold = Color::hex(0xFFC93C);
    let pool = Shape::new()
        .ellipse(0.0, 0.0, 76.0, 12.0)
        .fill(gold.alpha(0.22));
    let glow = halo((0.0, -150.0), 105.0, Color::hex(0xFFF6B0), gold, 0.95);
    let core = Shape::new()
        .circle(0.0, -150.0, 30.0)
        .fill(Color::hex(0xFFFBE6));
    Group::new().add(pool).add(glow).add(core)
}

/// Everything on the stage, laid out for one canvas.
struct View {
    origin: (f32, f32),
    w: f32,
    h: f32,
    cx: f32,
    /// Where the horizon of a flat road sits.
    hy: f32,
    /// Pixels a world unit covers at a depth of one.
    half: f32,
    /// The size of things drawn for a canvas 720 wide.
    unit: f32,
    scene: Group,
    sky: Shape,
    stars: Shape,
    glow: Shape,
    sun: Shape,
    sun_at: (f32, f32, f32),
    hills: [Shape; 3],
    period: f32,
    ground: Shape,
    ground_b: Shape,
    road: Shape,
    road_b: Shape,
    rumble_a: Shape,
    rumble_b: Shape,
    lane: Shape,
    arrows: Shape,
    edges: Shape,
    fog: Shape,
    fog_height: f32,
    far: Group,
    near: Group,
    shadow: Shape,
    craft: Group,
    trails: [Shape; 2],
    jets: [Shape; 2],
    streaks: Shape,
    sparks: Vec<Shape>,
    nodes: Vec<Vec<Group>>,
    flash: Shape,
    score: Text,
    best: Text,
    combo: Text,
    pips: Vec<Shape>,
    title: Text,
    subtitle: Text,
    banner: Text,
    popups: Vec<Text>,
}

impl View {
    fn new() -> Self {
        let port = stage::viewport();
        let (w, h) = (port.width.max(1.0), port.height.max(1.0));
        let cx = w / 2.0;
        let hy = h * 0.4;
        let half = w.min(h * 0.62) / 2.0;
        let unit = half / 360.0;
        let root = stage::root();
        let scene = Group::new().add_to(root);
        let span = w + MARGIN * 2.0;

        // The ground and the hills cover the rest.
        let sky = Shape::new()
            .rect(-MARGIN, -MARGIN, span, hy + h * 0.22 + MARGIN, 0.0)
            .add_to(scene);
        let mut random = Random::new(77);
        let stars = Shape::new().fill(Color::WHITE).add_to(scene);
        for _ in 0..70 {
            stars.circle(
                random.range(-MARGIN, w + MARGIN),
                random.range(-MARGIN, hy),
                random.range(0.8, 2.4) * unit,
            );
        }
        let sun_at = (cx + half * 0.42, hy - half * 0.5, half * 0.4);
        let glow = Shape::new()
            .circle(sun_at.0, sun_at.1, sun_at.2 * 2.0)
            .add_to(scene);
        let sun = Shape::new()
            .circle(sun_at.0, sun_at.1, sun_at.2)
            .add_to(scene);

        let period = w.max(720.0);
        let hills = [0.3, 0.2, 0.11].map(|height| {
            let steps = 28;
            let ridge: Vec<f32> = (0..steps)
                .map(|step| {
                    let peak = if step % 2 == 0 { 0.4 } else { 0.05 };
                    (peak + random.unit() * 0.6) * height * hy
                })
                .collect();
            let mut path = Path::new();
            path.move_to(-period, 300.0);
            for step in 0..=steps * 3 {
                let x = -period + step as f32 * period / steps as f32;
                path.line_to(x, -ridge[step % steps]);
            }
            path.line_to(period * 2.0, 300.0).close();
            Shape::new().path(&path).add_to(scene)
        });

        let flat = || Shape::new().add_to(scene);
        let ground = flat();
        let ground_b = flat();
        let rumble_a = flat();
        let rumble_b = flat();
        let road = flat();
        let road_b = flat();
        let lane = flat();
        let arrows = flat().fill(Color::hex(0xB6FF3C)).blend(Blend::Add);
        let edges = flat().cap(Cap::Round).join(Join::Round);
        let fog_height = h * 0.09;
        let fog = Shape::new()
            .rect(-MARGIN, -2.0, span, fog_height, 0.0)
            .add_to(scene);
        let far = Group::new().add_to(scene);

        let shadow = Shape::new()
            .ellipse(0.0, 0.0, 78.0, 13.0)
            .fill(Color::BLACK.alpha(0.4))
            .add_to(scene);
        let cyan = Color::hex(0x4DF3FF);
        let trails = [-1.0f32, 1.0].map(|side| {
            polygon(&[
                (side * 33.0, 0.0),
                (side * 47.0, 0.0),
                (side * 66.0, 150.0),
                (side * 28.0, 150.0),
            ])
            .fill_gradient(
                &Gradient::linear((0.0, 0.0), (0.0, 150.0))
                    .stop(0.0, cyan.alpha(0.7))
                    .stop(1.0, cyan.alpha(0.0)),
            )
        });
        let wings = polygon(&[
            (-96.0, 6.0),
            (-30.0, -16.0),
            (30.0, -16.0),
            (96.0, 6.0),
            (62.0, 15.0),
            (-62.0, 15.0),
        ])
        .fill(Color::hex(0x2B2F55))
        .stroke(3.0, cyan)
        .join(Join::Round);
        let fins = Shape::new()
            .path(Path::new().polygon(&[(-96.0, 6.0), (-88.0, -30.0), (-74.0, 2.0)]))
            .append(Path::new().polygon(&[(96.0, 6.0), (88.0, -30.0), (74.0, 2.0)]))
            .fill(Color::hex(0xFF3D81));
        let body = polygon(&[
            (-34.0, 12.0),
            (-26.0, -30.0),
            (0.0, -46.0),
            (26.0, -30.0),
            (34.0, 12.0),
            (0.0, 21.0),
        ])
        .fill_gradient(
            &Gradient::linear((0.0, -46.0), (0.0, 21.0))
                .stop(0.0, Color::hex(0xFFFFFF))
                .stop(1.0, Color::hex(0x7F8CC4)),
        );
        let canopy = Shape::new().ellipse(0.0, -22.0, 13.0, 11.0).fill_gradient(
            &Gradient::linear((0.0, -33.0), (0.0, -11.0))
                .stop(0.0, Color::hex(0x9AF8FF))
                .stop(1.0, Color::hex(0x1565A8)),
        );
        let pods = Shape::new()
            .circle(-40.0, 9.0, 12.0)
            .circle(40.0, 9.0, 12.0)
            .fill(Color::hex(0x10122A));
        let jets = [-40.0f32, 40.0].map(|x| halo((x, 9.0), 26.0, Color::WHITE, cyan, 1.0));
        let craft = Group::new()
            .add(trails[0])
            .add(trails[1])
            .add(wings)
            .add(fins)
            .add(body)
            .add(canopy)
            .add(pods)
            .add(jets[0])
            .add(jets[1])
            .add_to(scene);

        let near = Group::new().add_to(scene);
        let sparks = (0..36)
            .map(|_| {
                Shape::new()
                    .circle(0.0, 0.0, 7.0 * unit)
                    .blend(Blend::Add)
                    .visible(false)
                    .add_to(scene)
            })
            .collect();
        let streaks = Shape::new()
            .fill(Color::WHITE.alpha(0.5))
            .blend(Blend::Add)
            .add_to(scene);

        let make: [fn(usize) -> Group; 6] = [
            |index| spire(ACCENTS[index % 4]),
            |index| pylon(ACCENTS[index % 2]),
            |index| gate(ACCENTS[index % 4]),
            |_| block(),
            |_| mine(),
            |_| light(),
        ];
        let nodes = POOLS
            .iter()
            .zip(make)
            .map(|(&count, make)| (0..count).map(|index| make(index).visible(false)).collect())
            .collect();

        let hud = Group::new().at(port.x, port.y).add_to(root);
        let flash = Shape::new()
            .rect(0.0, 0.0, w, h, 0.0)
            .opacity(0.0)
            .add_to(hud);
        // Room for the cutout of a tall phone.
        let top = if h / w > 1.9 {
            86.0 * unit
        } else {
            26.0 * unit
        };
        let score = Text::new("0")
            .size(64.0 * unit)
            .color(Color::WHITE)
            .italic(0.2)
            .at(28.0 * unit, top)
            .add_to(hud);
        let best = Text::new("")
            .size(24.0 * unit)
            .color(Color::hex(0xBFC6FF))
            .at(30.0 * unit, top + 74.0 * unit)
            .add_to(hud);
        let combo = Text::new("")
            .size(44.0 * unit)
            .color(Color::hex(0xFFD23F))
            .italic(0.2)
            .align(1.0, 0.0)
            .at(w - 28.0 * unit, top + 44.0 * unit)
            .add_to(hud);
        let pips = (0..3)
            .map(|index| {
                let x = w - (44.0 + index as f32 * 40.0) * unit;
                let y = top + 20.0 * unit;
                let r = 14.0 * unit;
                polygon(&[(x, y - r), (x + r, y), (x, y + r), (x - r, y)])
                    .fill(Color::hex(0x4DF3FF))
                    .add_to(hud)
            })
            .collect();
        let title = Text::new("SKIMMER")
            .size(118.0 * unit)
            .color(Color::WHITE)
            .outline(5.0 * unit, Color::hex(0xFF3D81))
            .italic(0.22)
            .centered()
            .at(cx, h * 0.2)
            .add_to(hud);
        let subtitle = Text::new("drag to steer   tap to fly")
            .size(30.0 * unit)
            .color(Color::WHITE)
            .centered()
            .at(cx, h * 0.2 + 96.0 * unit)
            .add_to(hud);
        let banner = Text::new("")
            .size(58.0 * unit)
            .color(Color::WHITE)
            .italic(0.22)
            .spacing(1.3, 1.0)
            .centered()
            .visible(false)
            .add_to(hud);
        let popups = (0..5)
            .map(|_| {
                Text::new("")
                    .size(38.0 * unit)
                    .italic(0.2)
                    .centered()
                    .visible(false)
                    .add_to(hud)
            })
            .collect();

        Self {
            origin: (port.x, port.y),
            w,
            h,
            cx,
            hy,
            half,
            unit,
            scene,
            sky,
            stars,
            glow,
            sun,
            sun_at,
            hills,
            period,
            ground,
            ground_b,
            road,
            road_b,
            rumble_a,
            rumble_b,
            lane,
            arrows,
            edges,
            fog,
            fog_height,
            far,
            near,
            shadow,
            craft,
            trails,
            jets,
            streaks,
            sparks,
            nodes,
            flash,
            score,
            best,
            combo,
            pips,
            title,
            subtitle,
            banner,
            popups,
        }
    }

    fn node(&self, object: &Object) -> Option<Group> {
        (object.slot != NONE).then(|| self.nodes[object.kind as usize][object.slot as usize])
    }

    fn paint(&self, palette: &Palette) {
        let hy = self.hy;
        self.sky.fill_gradient(
            &Gradient::linear((0.0, -MARGIN), (0.0, hy + self.h * 0.04))
                .stop(0.0, palette.sky[0])
                .stop(0.6, palette.sky[1])
                .stop(1.0, palette.sky[2]),
        );
        self.stars.opacity(palette.stars);
        let (x, y, radius) = self.sun_at;
        self.glow.fill_gradient(
            &Gradient::radial((x, y), radius * 2.0)
                .stop(0.0, palette.sun[0].alpha(0.7))
                .stop(0.5, palette.sun[1].alpha(0.3))
                .stop(1.0, palette.sun[1].alpha(0.0)),
        );
        self.sun.fill_gradient(
            &Gradient::linear((x, y - radius), (x, y + radius))
                .stop(0.0, palette.sun[0])
                .stop(1.0, palette.sun[1]),
        );
        for (hill, color) in self.hills.iter().zip(palette.hills) {
            hill.fill(color);
        }
        self.ground.fill(palette.ground[0]);
        self.ground_b.fill(palette.ground[1]);
        self.road.fill(palette.road[0]);
        self.road_b.fill(palette.road[1]);
        self.rumble_a.fill(palette.rumble[0]);
        self.rumble_b.fill(palette.rumble[1]);
        self.lane.fill(palette.lane.alpha(0.75));
        self.edges.stroke(3.0 * self.unit, palette.edge);
        self.fog.fill_gradient(
            &Gradient::linear((0.0, 0.0), (0.0, self.fog_height))
                .stop(0.0, palette.sky[2].alpha(0.85))
                .stop(1.0, palette.sky[2].alpha(0.0)),
        );
    }
}

struct Game {
    view: View,
    sounds: Sounds,
    paused: bool,
    music_left: f32,
    banner_left: f32,
    free: Vec<Vec<u16>>,
    random: Random,
    mode: Mode,
    time: f32,

    // The road: where the camera is, and what has been made ahead of it.
    segment: u32,
    offset: f32,
    made: u32,
    curves: [f32; RING],
    heights: [f32; RING],
    section: u32,
    curve: f32,
    curve_goal: f32,
    height: f32,
    slope: f32,
    slope_goal: f32,
    next_row: u32,
    lights_left: u32,
    lights_lane: usize,
    lights_next: u32,
    objects: VecDeque<Object>,
    painted: u32,

    // Where each segment's near edge lands on the canvas this frame.
    ex: [f32; DRAW + 1],
    ey: [f32; DRAW + 1],
    ek: [f32; DRAW + 1],
    wx: [f32; DRAW + 1],
    wy: [f32; DRAW + 1],
    clip: [f32; DRAW + 1],
    paths: [Path; 10],
    moved: Vec<Node>,
    transforms: Vec<Transform>,
    crossed: Vec<(usize, f32)>,

    // The skimmer.
    speed: f32,
    lateral: f32,
    aim: f32,
    slide: f32,
    steer: f32,
    drag: Option<f32>,
    scenery: f32,
    place: (f32, f32),
    boost: f32,
    safe: f32,
    shake: f32,
    flash: f32,

    flown: f32,
    since: f32,
    points: u32,
    best: u32,
    shown_points: u32,
    shown_combo: u32,
    combo: u32,
    combo_left: f32,
    shields: usize,
    sparks: Vec<Spark>,
    next_spark: usize,
    popups: Vec<Popup>,
    next_popup: usize,
    streaks: [(f32, f32); 18],
}

impl Game {
    fn curve_at(&self, segment: u32) -> f32 {
        self.curves[segment as usize % RING]
    }

    fn height_at(&self, segment: u32) -> f32 {
        self.heights[segment as usize % RING]
    }

    fn difficulty(&self) -> f32 {
        1.0 - (-self.flown / 90.0).exp()
    }

    /// Lays road until it reaches past what the camera can see.
    fn lay_road(&mut self) {
        while self.made < self.segment + DRAW as u32 + 3 {
            let index = self.made;
            if self.section == 0 {
                self.section = 16 + self.random.next_u32() % 40;
                let wild = if index < 60 { 0.0 } else { 1.0 };
                self.curve_goal = if self.random.unit() < 0.3 {
                    0.0
                } else {
                    let turn = self.random.range(1.0, 3.2);
                    if self.random.unit() < 0.5 {
                        turn * wild
                    } else {
                        -turn * wild
                    }
                };
                self.slope_goal = self.random.range(-60.0, 60.0) * wild;
            }
            self.section -= 1;
            self.curve += (self.curve_goal - self.curve) * 0.09;
            let level = self.slope_goal - self.height * 0.02;
            self.slope += (level - self.slope) * 0.07;
            self.height += self.slope;
            self.curves[index as usize % RING] = self.curve;
            self.heights[index as usize % RING] = self.height;
            self.furnish(index);
            self.made += 1;
        }
    }

    /// Puts scenery, and what the run is about, on a new segment.
    fn furnish(&mut self, index: u32) {
        if index % 90 == 45 {
            self.place_object(Kind::Gate, index, 0.0);
        }
        if index.is_multiple_of(8) {
            self.place_object(Kind::Pylon, index, -1.3);
            self.place_object(Kind::Pylon, index, 1.3);
        } else if index.is_multiple_of(2) {
            let side = if index.is_multiple_of(4) { -1.0 } else { 1.0 };
            let reach = self.random.range(1.75, 2.9);
            self.place_object(Kind::Spire, index, side * reach);
        }
        if self.mode != Mode::Flying {
            return;
        }

        if self.lights_left > 0 && index >= self.lights_next {
            self.place_object(Kind::Light, index, LANES[self.lights_lane]);
            self.lights_left -= 1;
            self.lights_next = index + 2;
        }
        if index < self.next_row {
            return;
        }
        let hard = self.difficulty();
        let lane = self.random.next_u32() as usize % 3;
        let roll = self.random.unit();
        if roll < 0.3 && self.lights_left == 0 {
            self.lights_left = 4 + self.random.next_u32() % 4;
            self.lights_lane = lane;
            self.lights_next = index;
        } else if roll < 0.4 {
            self.place_object(Kind::Arrow, index, LANES[lane]);
        } else if roll < 0.4 + 0.16 * hard {
            self.place_object(Kind::Mine, index, 0.0);
        } else {
            let busy = (self.lights_left > 0).then_some(self.lights_lane);
            let first = if busy == Some(lane) {
                (lane + 1) % 3
            } else {
                lane
            };
            self.place_object(Kind::Block, index, LANES[first]);
            if self.random.unit() < hard * 0.6 {
                let second = (first + 1 + self.random.next_u32() as usize % 2) % 3;
                if busy != Some(second) {
                    self.place_object(Kind::Block, index, LANES[second]);
                }
            }
        }
        let gap = 10.0 - 4.5 * hard + self.random.range(0.0, 3.0);
        self.next_row = index + gap as u32;
    }

    fn place_object(&mut self, kind: Kind, segment: u32, lateral: f32) {
        let slot = match kind {
            Kind::Arrow => NONE,
            _ => match self.free[kind as usize].pop() {
                Some(slot) => slot,
                None => return,
            },
        };
        let object = Object {
            segment,
            lateral,
            kind,
            slot,
            phase: self.random.range(0.0, core::f32::consts::TAU),
            near: false,
            gone: false,
            shown: false,
            faded: false,
        };
        if let Some(node) = self.view.node(&object) {
            // The newest is the farthest: it goes under all the others.
            let farthest = self
                .objects
                .iter()
                .rev()
                .find(|other| other.slot != NONE && !other.near)
                .and_then(|other| self.view.node(other));
            match farthest {
                Some(farthest) => node.below(farthest),
                None => node.add_to(self.view.far),
            };
        }
        self.objects.push_back(object);
    }

    /// Puts every object's node back in its layer, far to near.
    fn restack(&mut self) {
        for object in self.objects.iter_mut().rev() {
            object.shown = false;
            object.faded = false;
            if let Some(node) = self.view.node(object) {
                node.add_to(if object.near {
                    self.view.near
                } else {
                    self.view.far
                });
            }
        }
    }

    fn start(&mut self) {
        self.mode = Mode::Flying;
        self.random = Random::new(self.time.to_bits() ^ 0x5EED_1234);
        self.flown = 0.0;
        self.points = 0;
        self.combo = 1;
        self.combo_left = 0.0;
        self.shields = 3;
        self.boost = 0.0;
        self.safe = 0.0;
        self.aim = self.lateral;
        self.lights_left = 0;
        self.next_row = self.made + 6;
        // What the last run left on the road ahead is no longer in the way.
        for object in self.objects.iter_mut() {
            let scenery = matches!(object.kind, Kind::Spire | Kind::Pylon | Kind::Gate);
            object.gone |= !scenery;
        }
        self.view.title.visible(false);
        self.view.subtitle.visible(false);
        play(self.sounds.start, 0.7, 1.0);
        self.announce(self.segment / ZONE);
    }

    fn announce(&mut self, zone: u32) {
        self.banner_left = 2.4;
        self.view.banner.set(ZONES[zone as usize % 4]).visible(true);
    }

    fn end(&mut self) {
        self.mode = Mode::Over;
        self.since = 0.0;
        self.boost = 0.0;
        self.best = self.best.max(self.points);
        self.view.title.set("WIPEOUT").visible(true);
        self.view
            .subtitle
            .set(&format!("{} points   tap to fly again", self.points))
            .visible(true);
        emit(&format!("score:{}", self.points));
        play(self.sounds.over, 0.8, 1.0);
    }

    fn burst(&mut self, color: Color, count: usize, force: f32) {
        let (x, y) = self.place;
        let unit = self.view.unit;
        for _ in 0..count {
            let angle = self.random.range(0.0, core::f32::consts::TAU);
            let speed = self.random.range(0.3, 1.0) * force * unit;
            let span = self.random.range(0.35, 0.8);
            let index = self.next_spark;
            self.next_spark = (index + 1) % self.sparks.len();
            self.sparks[index] = Spark {
                x,
                y: y - 40.0 * unit,
                vx: angle.cos() * speed,
                vy: angle.sin() * speed - 0.4 * force * unit,
                life: span,
                span,
            };
            self.view.sparks[index].fill(color).visible(true);
        }
    }

    fn popup(&mut self, text: &str, color: Color) {
        let index = self.next_popup;
        self.next_popup = (index + 1) % self.popups.len();
        let (x, y) = self.place;
        self.popups[index] = Popup {
            x,
            y: y - 110.0 * self.view.unit,
            life: 1.0,
        };
        self.view.popups[index].set(text).color(color).visible(true);
    }

    fn simulate(&mut self, dt: f32) {
        let curve = self.curve_at(self.segment + 3);
        let off_road = self.lateral.abs() > 1.08;
        let goal = match self.mode {
            Mode::Title => 13.0,
            Mode::Over => 3.0,
            Mode::Flying => {
                let pace = 18.0 + 18.0 * self.difficulty();
                let pace = if self.boost > 0.0 { pace * 1.35 } else { pace };
                if off_road {
                    pace * 0.55
                } else {
                    pace
                }
            }
        };
        let rate = if self.boost > 0.0 { 4.0 } else { 1.6 };
        self.speed += (goal - self.speed) * (1.0 - (-rate * dt).exp());
        self.offset += self.speed * dt;
        while self.offset >= 1.0 {
            self.offset -= 1.0;
            self.segment += 1;
        }
        self.lay_road();

        let fast = self.speed / 40.0;
        match self.mode {
            Mode::Flying => {
                self.flown += dt;
                // A bend carries the skimmer outward.
                self.aim += (self.steer * 2.6 - curve * fast * fast * 0.3) * dt;
                self.aim = self.aim.clamp(-1.3, 1.3);
                let gained = self.speed * dt * 0.8;
                self.points += (gained + self.random.unit()) as u32;
                self.combo_left -= dt;
                if self.combo_left <= 0.0 {
                    self.combo = 1;
                }
                if off_road {
                    self.shake = self.shake.max(0.25);
                }
            }
            Mode::Title => self.aim = (self.time * 0.6).sin() * 0.45,
            Mode::Over => self.since += dt,
        }
        let before = self.lateral;
        self.lateral += (self.aim - self.lateral) * (1.0 - (-11.0 * dt).exp());
        self.slide = (self.lateral - before) / dt.max(0.001);
        self.scenery += curve * self.speed * dt * 1.5;
        self.boost = (self.boost - dt).max(0.0);
        self.safe = (self.safe - dt).max(0.0);
        self.shake = (self.shake - dt * 2.2).max(0.0);
        self.flash = (self.flash - dt * 2.5).max(0.0);
    }

    /// Projects the road and redraws it.
    fn draw_road(&mut self) {
        let zone = self.segment / ZONE;
        let into = self.segment % ZONE;
        let t = into.saturating_sub(ZONE - BLEND) as f32 / BLEND as f32;
        let t = t * t * (3.0 - 2.0 * t);
        let key = zone * 256 + (t * 255.0) as u32;
        if self.mode == Mode::Flying && into == ZONE - BLEND / 2 && self.banner_left <= 0.0 {
            self.announce(zone + 1);
        }
        if key != self.painted {
            self.painted = key;
            let from = &PALETTES[zone as usize % 4];
            let to = &PALETTES[(zone as usize + 1) % 4];
            self.view.paint(&blend(from, to, t));
        }

        let view = &self.view;
        let (base, frac) = (self.segment, self.offset);
        // The faster, the wider the lens.
        let depth = 0.86 - 0.12 * (self.speed / 50.0).min(1.0);
        let reach = depth * view.half;
        let ahead = PLAYER_N + frac;
        let under = ahead as usize;
        let cam_x = self.lateral * ROAD * 0.55;

        let (mut x, mut dx) = (0.0, -self.curve_at(base) * frac);
        for n in 0..=DRAW {
            let index = base + n as u32;
            let z = (n as f32 - frac) * SEG;
            let (mut wx, mut wy) = (x, self.height_at(index));
            // An edge behind the lens is moved along its segment to in front of it.
            if z < NEAR {
                let along = (NEAR - z) / SEG;
                wx += dx * along;
                wy += (self.height_at(index + 1) - wy) * along;
            }
            self.wx[n] = wx;
            self.wy[n] = wy;
            self.ek[n] = reach / z.max(NEAR);
            x += dx;
            dx += self.curve_at(index);
        }
        let spot = ahead - under as f32;
        let floor = self.wy[under] + (self.wy[under + 1] - self.wy[under]) * spot;
        let centre = self.wx[under] + (self.wx[under + 1] - self.wx[under]) * spot;
        let cam_y = CAM_H + floor;
        for n in 0..=DRAW {
            self.ex[n] = view.cx + self.ek[n] * (self.wx[n] - cam_x);
            self.ey[n] = view.hy + self.ek[n] * (cam_y - self.wy[n]);
        }
        let k = reach / (PLAYER_N * SEG);
        self.place = (
            view.cx + k * (centre + self.lateral * ROAD - cam_x),
            view.hy + k * CAM_H,
        );

        for path in &mut self.paths {
            path.clear();
        }
        let [ground, ground_b, road, road_b, rumble_a, rumble_b, lane, left, right, _] =
            &mut self.paths;
        let (edge_l, edge_r) = (-MARGIN, view.w + MARGIN);
        let mut horizon = view.h + MARGIN;
        let mut joined = false;
        for n in 0..DRAW {
            self.clip[n] = horizon;
            let (y1, y2) = (self.ey[n], self.ey[n + 1]);
            // Over a crest, or behind one.
            if y2 >= y1 || y2 >= horizon {
                joined = false;
                continue;
            }
            let (mut c1, mut k1, mut y1) = (self.ex[n], self.ek[n], y1);
            if y1 > horizon {
                let cut = (horizon - y1) / (y2 - y1);
                c1 += (self.ex[n + 1] - c1) * cut;
                k1 += (self.ek[n + 1] - k1) * cut;
                y1 = horizon;
                joined = false;
            }
            let (c2, k2) = (self.ex[n + 1], self.ek[n + 1]);
            let (w1, w2) = (k1 * ROAD, k2 * ROAD);
            let (r1, r2) = (w1 * 1.14, w2 * 1.14);
            let index = base + n as u32;
            let odd = (index / 3) % 2 == 1;

            quad(road, c1 - w1, c1 + w1, y1, c2 - w2, c2 + w2, y2);
            quad(rumble_a, c1 - r1, c1 + r1, y1, c2 - r2, c2 + r2, y2);
            if odd {
                quad(ground_b, edge_l, edge_r, y1, edge_l, edge_r, y2);
                quad(road_b, c1 - w1, c1 + w1, y1, c2 - w2, c2 + w2, y2);
                quad(rumble_b, c1 - r1, c1 - w1, y1, c2 - r2, c2 - w2, y2);
                quad(rumble_b, c1 + w1, c1 + r1, y1, c2 + w2, c2 + r2, y2);
            }
            if index % 4 < 2 {
                for side in [-1.0f32, 1.0] {
                    let (m1, m2) = (c1 + side * w1 / 3.0, c2 + side * w2 / 3.0);
                    let (t1, t2) = (w1 * 0.02, w2 * 0.02);
                    quad(lane, m1 - t1, m1 + t1, y1, m2 - t2, m2 + t2, y2);
                }
            }
            if !joined {
                left.move_to(c1 - w1, y1);
                right.move_to(c1 + w1, y1);
                joined = true;
            }
            left.line_to(c2 - w2, y2);
            right.line_to(c2 + w2, y2);
            horizon = y2;
        }
        self.clip[DRAW] = horizon;
        quad(
            ground,
            edge_l,
            edge_r,
            view.h + MARGIN,
            edge_l,
            edge_r,
            horizon,
        );

        view.ground.path(ground);
        view.ground_b.path(ground_b);
        view.road.path(road);
        view.road_b.path(road_b);
        view.rumble_a.path(rumble_a);
        view.rumble_b.path(rumble_b);
        view.lane.path(lane);
        view.edges.path(left).append(right);
        view.fog.at(0.0, horizon);
        let lift = horizon + 2.0;
        for (hill, drift) in view.hills.iter().zip([0.25f32, 0.5, 0.9]) {
            let shift = (self.scenery * drift * view.unit).rem_euclid(view.period);
            hill.at(-shift, lift);
        }

        let (sin, cos) = (self.time * 47.0).sin_cos();
        let jolt = self.shake * 14.0 * view.unit;
        // Level edges are much the cheapest to fill: the world shakes but never tilts.
        view.scene
            .at(view.origin.0 + sin * jolt, view.origin.1 + cos * jolt);
    }

    fn draw_objects(&mut self) {
        let (base, frac) = (self.segment, self.offset);
        while self
            .objects
            .front()
            .is_some_and(|object| object.segment <= base)
        {
            let object = self.objects.pop_front().unwrap();
            if let Some(node) = self.view.node(&object) {
                node.visible(false);
                self.free[object.kind as usize].push(object.slot);
            }
        }

        self.moved.clear();
        self.transforms.clear();
        self.crossed.clear();
        let arrows = &mut self.paths[9];
        arrows.clear();
        let mut nearer: Option<Group> = None;
        for index in 0..self.objects.len() {
            let mut object = self.objects[index];
            let node = self.view.node(&object);
            let n = (object.segment - base) as usize;
            let distance = n as f32 - frac;
            let lateral = match object.kind {
                Kind::Mine => (self.time * 1.6 + object.phase).sin() * 0.7,
                _ => object.lateral,
            };
            if !object.near && distance < PLAYER_N {
                object.near = true;
                if !object.gone {
                    self.crossed.push((index, lateral));
                }
                if let Some(node) = node {
                    match nearer {
                        Some(nearer) => node.below(nearer),
                        None => node.add_to(self.view.near),
                    };
                }
            }
            if object.near {
                nearer = node.or(nearer);
            }

            let mut hidden = object.gone || n >= DRAW || self.ey[n] > self.clip[n] + 1.0;
            if let (false, Some(_)) = (hidden, node) {
                let (k, (wide, tall)) = (self.ek[n], REACH[object.kind as usize]);
                let aside = (self.ex[n] + k * lateral * ROAD - self.view.cx).abs() - k * wide;
                hidden = k > LARGEST
                    || aside > self.view.w / 2.0 + MARGIN
                    || self.ey[n] - k * tall > self.view.h + MARGIN;
            }
            match node {
                None if !hidden
                    && self.ey[n] < self.view.h + MARGIN * 3.0
                    && self.ey[n + 1] < self.ey[n] =>
                {
                    let (c1, w1, y1) = (self.ex[n], self.ek[n] * ROAD, self.ey[n]);
                    let (c2, w2, y2) = (self.ex[n + 1], self.ek[n + 1] * ROAD, self.ey[n + 1]);
                    let (m1, m2) = (c1 + lateral * w1, c2 + lateral * w2);
                    let notch = (y1 - y2) * 0.45;
                    arrows
                        .move_to(m1 - w1 * 0.26, y1)
                        .line_to(m1, y1 - notch)
                        .line_to(m1 + w1 * 0.26, y1)
                        .line_to(m2 + w2 * 0.26, y2)
                        .line_to(m2, y2 - notch * 0.6)
                        .line_to(m2 - w2 * 0.26, y2)
                        .close();
                }
                Some(node) if hidden => {
                    if object.shown {
                        node.visible(false);
                        object.shown = false;
                    }
                }
                Some(node) => {
                    if !object.shown {
                        node.visible(true);
                        object.shown = true;
                    }
                    let fade = ((DRAW as f32 - distance) / 12.0).clamp(0.0, 1.0);
                    if fade < 1.0 || object.faded {
                        node.opacity(fade);
                        object.faded = fade < 1.0;
                    }
                    let k = self.ek[n];
                    let bob = match object.kind {
                        Kind::Light | Kind::Mine => (self.time * 4.0 + object.phase).sin() * 22.0,
                        _ => 0.0,
                    };
                    // A lamp reaches toward the road.
                    let facing = if object.kind == Kind::Pylon && lateral > 0.0 {
                        -k
                    } else {
                        k
                    };
                    self.moved.push(node.node());
                    self.transforms.push(Transform {
                        a: facing,
                        b: 0.0,
                        c: 0.0,
                        d: k,
                        tx: self.ex[n] + k * lateral * ROAD,
                        ty: self.ey[n] - k * bob,
                    });
                }
                None => {}
            }
            self.objects[index] = object;
        }
        stage::set_transforms(&self.moved, &self.transforms);
        self.view.arrows.path(&self.paths[9]);

        if self.mode != Mode::Flying {
            return;
        }
        for hit in 0..self.crossed.len() {
            let (index, lateral) = self.crossed[hit];
            let gap = (lateral - self.lateral).abs();
            match self.objects[index].kind {
                Kind::Light if gap < 0.36 => {
                    self.objects[index].gone = true;
                    self.combo = (self.combo + 1).min(9);
                    self.combo_left = 2.6;
                    let gain = 10 * self.combo;
                    self.points += gain;
                    play(self.sounds.light, 0.6, 0.9 + self.combo as f32 * 0.07);
                    self.burst(Color::hex(0xFFD23F), 7, 420.0);
                    self.popup(&format!("+{gain}"), Color::hex(0xFFE27A));
                }
                Kind::Arrow if gap < 0.36 => {
                    self.boost = 2.4;
                    self.flash = 0.3;
                    play(self.sounds.boost, 0.7, 1.0);
                    self.view.flash.fill(Color::hex(0xB6FF3C));
                    self.burst(Color::hex(0xB6FF3C), 10, 520.0);
                    self.popup("BOOST", Color::hex(0xB6FF3C));
                }
                Kind::Block | Kind::Mine if self.safe <= 0.0 => {
                    let reach = if self.objects[index].kind == Kind::Block {
                        0.37
                    } else {
                        0.3
                    };
                    if gap < reach {
                        self.crash();
                    } else if gap < reach + 0.24 {
                        let gain = 25 * self.combo;
                        self.points += gain;
                        self.combo_left = 2.6;
                        play(self.sounds.close, 0.6, 1.0);
                        self.popup(&format!("CLOSE +{gain}"), Color::hex(0x4DF3FF));
                    }
                }
                _ => {}
            }
        }
    }

    fn crash(&mut self) {
        self.shields = self.shields.saturating_sub(1);
        self.safe = 1.5;
        self.speed *= 0.4;
        self.boost = 0.0;
        self.shake = 1.0;
        self.flash = 0.8;
        self.combo = 1;
        self.view.flash.fill(Color::hex(0xFF3B5C));
        play(self.sounds.crash, 0.9, 1.0);
        self.burst(Color::hex(0xFF6B4A), 16, 620.0);
        if self.shields == 0 {
            self.end();
        }
    }

    fn draw_skimmer(&mut self) {
        let view = &self.view;
        let (x, y) = self.place;
        let size = view.unit * 1.1;
        let hover = (34.0 + (self.time * 3.2).sin() * 5.0) * size;
        let tilt = (self.slide * 16.0).clamp(-24.0, 24.0);
        view.craft.pose(x, y - hover, tilt, size);
        view.shadow.pose(x, y, 0.0, size);
        // Just hit: it blinks while nothing can touch it.
        let blink = self.safe > 0.0 && (self.time * 16.0).sin() > 0.0;
        view.craft.opacity(if blink { 0.35 } else { 1.0 });
        let thrust = (self.speed / 28.0).clamp(0.2, 2.0) * if self.boost > 0.0 { 1.5 } else { 1.0 };
        for (index, trail) in view.trails.iter().enumerate() {
            let flicker = 1.0 + 0.12 * (self.time * 31.0 + index as f32 * 2.0).sin();
            trail.transform(Transform {
                d: thrust * flicker,
                ty: 9.0,
                ..Transform::IDENTITY
            });
        }
        for (index, jet) in view.jets.iter().enumerate() {
            jet.opacity(0.75 + 0.25 * (self.time * 27.0 + index as f32).sin());
        }
    }

    fn draw_effects(&mut self, dt: f32) {
        let view = &self.view;
        // Streaks fly out from the middle of the road when it gets fast.
        let rush = ((self.speed - 30.0) / 16.0).clamp(0.0, 1.0);
        let streaks = &mut self.paths[9];
        streaks.clear();
        if rush > 0.0 {
            let (cx, cy) = (view.cx, view.hy + view.h * 0.05);
            let length = view.h * 0.9;
            for (angle, phase) in self.streaks.iter_mut() {
                *phase = (*phase + dt * (0.9 + rush)).fract();
                let (sin, cos) = angle.sin_cos();
                let from = *phase * *phase * length + view.half * 0.25;
                let to = from * (1.0 + 0.22 * rush);
                let thick = from * 0.006;
                streaks
                    .move_to(cx + cos * from, cy + sin * from)
                    .line_to(cx + cos * to - sin * thick, cy + sin * to + cos * thick)
                    .line_to(cx + cos * to + sin * thick, cy + sin * to - cos * thick)
                    .close();
            }
        }
        view.streaks.path(streaks).opacity(rush * 0.7);

        for (spark, shape) in self.sparks.iter_mut().zip(&view.sparks) {
            if spark.life <= 0.0 {
                continue;
            }
            spark.life -= dt;
            if spark.life <= 0.0 {
                shape.visible(false);
                continue;
            }
            spark.vy += 900.0 * view.unit * dt;
            spark.x += spark.vx * dt;
            spark.y += spark.vy * dt;
            let left = spark.life / spark.span;
            shape.pose(spark.x, spark.y, 0.0, 0.4 + left).opacity(left);
        }
    }

    fn draw_hud(&mut self, dt: f32) {
        let view = &self.view;
        view.flash.opacity(self.flash * 0.45);
        if self.points != self.shown_points {
            self.shown_points = self.points;
            view.score.set(&format!("{}", self.points));
        }
        let combo = if self.mode == Mode::Flying {
            self.combo
        } else {
            0
        };
        if combo != self.shown_combo {
            self.shown_combo = combo;
            view.combo.set(&if combo > 1 {
                format!("x{combo}")
            } else {
                String::new()
            });
            view.best.set(&if self.best > 0 {
                format!("BEST {}", self.best)
            } else {
                String::new()
            });
        }
        for (index, pip) in view.pips.iter().enumerate() {
            pip.opacity(if index < self.shields { 1.0 } else { 0.18 });
        }
        if self.mode != Mode::Flying {
            let pulse = 0.65 + 0.35 * (self.time * 3.0).sin();
            view.subtitle.opacity(pulse);
        }
        if self.banner_left > 0.0 {
            self.banner_left -= dt;
            let shown =
                (self.banner_left * 2.0).min(1.0) * ((2.4 - self.banner_left) * 4.0).min(1.0);
            let drift = (2.4 - self.banner_left) * 14.0 * view.unit;
            view.banner
                .at(view.cx, view.h * 0.27 - drift)
                .opacity(shown.max(0.0))
                .visible(self.banner_left > 0.0);
        }
        for (popup, text) in self.popups.iter_mut().zip(&view.popups) {
            if popup.life <= 0.0 {
                continue;
            }
            popup.life -= dt * 1.3;
            if popup.life <= 0.0 {
                text.visible(false);
                continue;
            }
            popup.y -= 90.0 * view.unit * dt;
            let grow = 1.0 + (1.0 - popup.life) * 0.25;
            text.pose(popup.x, popup.y, 0.0, grow)
                .opacity(popup.life.min(0.5) * 2.0);
        }
    }
}

impl Script for Game {
    fn init() -> Self {
        let mut random = Random::new(2026);
        let mut streaks = [(0.0, 0.0); 18];
        for (index, streak) in streaks.iter_mut().enumerate() {
            // Downward and sideways: over the road, not across the sky.
            let spread = index as f32 / 17.0;
            *streak = (
                core::f32::consts::PI * (0.04 + 0.92 * spread) + random.range(-0.05, 0.05),
                random.unit(),
            );
        }
        let mut game = Self {
            view: View::new(),
            sounds: Sounds {
                light: Sound::load("light.wav"),
                boost: Sound::load("boost.wav"),
                crash: Sound::load("crash.wav"),
                close: Sound::load("close.wav"),
                start: Sound::load("start.wav"),
                over: Sound::load("over.wav"),
                music: Sound::load("music.wav"),
            },
            paused: false,
            music_left: 0.0,
            banner_left: 0.0,
            free: POOLS
                .iter()
                .map(|&count| (0..count as u16).rev().collect())
                .collect(),
            random,
            mode: Mode::Title,
            time: 0.0,
            segment: 0,
            offset: 0.0,
            made: 0,
            curves: [0.0; RING],
            heights: [0.0; RING],
            section: 0,
            curve: 0.0,
            curve_goal: 0.0,
            height: 0.0,
            slope: 0.0,
            slope_goal: 0.0,
            next_row: 0,
            lights_left: 0,
            lights_lane: 0,
            lights_next: 0,
            objects: VecDeque::new(),
            painted: u32::MAX,
            ex: [0.0; DRAW + 1],
            ey: [0.0; DRAW + 1],
            ek: [0.0; DRAW + 1],
            wx: [0.0; DRAW + 1],
            wy: [0.0; DRAW + 1],
            clip: [0.0; DRAW + 1],
            paths: core::array::from_fn(|_| Path::new()),
            moved: Vec::new(),
            transforms: Vec::new(),
            crossed: Vec::new(),
            speed: 13.0,
            lateral: 0.0,
            aim: 0.0,
            slide: 0.0,
            steer: 0.0,
            drag: None,
            scenery: 0.0,
            place: (0.0, 0.0),
            boost: 0.0,
            safe: 0.0,
            shake: 0.0,
            flash: 0.0,
            flown: 0.0,
            since: 0.0,
            points: 0,
            best: 0,
            shown_points: 0,
            shown_combo: u32::MAX,
            combo: 1,
            combo_left: 0.0,
            shields: 3,
            sparks: vec![Spark::default(); 36],
            next_spark: 0,
            popups: vec![Popup::default(); 5],
            next_popup: 0,
            streaks,
        };
        game.lay_road();
        game
    }

    fn update(&mut self, dt: f32) {
        if self.paused {
            return;
        }
        // The music starts with the first run: a browser plays nothing sooner.
        if self.flown > 0.0 || self.mode != Mode::Title {
            self.music_left -= dt;
            if self.music_left <= 0.0 {
                play(self.sounds.music, 0.5, 1.0);
                self.music_left = (self.music_left + MUSIC).max(MUSIC * 0.5);
            }
        }
        let dt = dt.min(0.05);
        self.time += dt;
        self.simulate(dt);
        self.draw_road();
        self.draw_objects();
        self.draw_skimmer();
        self.draw_effects(dt);
        self.draw_hud(dt);
    }

    fn pointer(&mut self, pointer: Pointer) {
        match pointer.kind {
            PointerKind::Down => {
                self.drag = Some(pointer.x);
                match self.mode {
                    Mode::Title => self.start(),
                    Mode::Over if self.since > 0.8 => self.start(),
                    _ => {}
                }
            }
            PointerKind::Move if self.mode == Mode::Flying => {
                if let Some(last) = self.drag {
                    // A drag of under half the canvas crosses the road.
                    self.aim += (pointer.x - last) / (self.view.w * 0.21);
                    self.aim = self.aim.clamp(-1.3, 1.3);
                    self.drag = Some(pointer.x);
                }
            }
            PointerKind::Move => {}
            _ => self.drag = None,
        }
    }

    fn message(&mut self, message: &str) {
        match message {
            "pause" if !self.paused => {
                self.paused = true;
                if let Some(music) = self.sounds.music {
                    music.stop();
                }
            }
            "resume" => {
                self.paused = false;
                self.music_left = 0.0;
            }
            _ => {}
        }
    }

    fn key(&mut self, key: Key) {
        let direction = match key.name {
            "ArrowLeft" | "a" => -1.0,
            "ArrowRight" | "d" => 1.0,
            " " | "Enter" if key.down => {
                match self.mode {
                    Mode::Title => self.start(),
                    Mode::Over if self.since > 0.8 => self.start(),
                    _ => {}
                }
                return;
            }
            _ => return,
        };
        if key.down {
            self.steer = direction;
        } else if self.steer == direction {
            self.steer = 0.0;
        }
    }

    fn resize(&mut self, _width: f32, _height: f32) {
        let port = stage::viewport();
        let same =
            (port.width - self.view.w).abs() < 0.5 && (port.height - self.view.h).abs() < 0.5;
        if same && (port.x, port.y) == self.view.origin {
            return;
        }
        stage::clear();
        self.view = View::new();
        self.painted = u32::MAX;
        self.shown_points = u32::MAX;
        self.shown_combo = u32::MAX;
        self.restack();
        if self.mode == Mode::Flying {
            self.view.title.visible(false);
            self.view.subtitle.visible(false);
        }
    }
}

script!(Game);
