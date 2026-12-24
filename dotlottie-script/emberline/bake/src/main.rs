//! Makes what Emberline has in its .lottie. Each picture by itself, so that they can be made at
//! once:
//!
//!     emberline-bake moves <folder of .bvh> <file>
//!     emberline-bake sounds <folder>
//!     emberline-bake sheet <file.png> <.bvh ...>
//!     emberline-bake picture <name> <file.png> <rays a pixel> <scale>
//!
//! A name that begins with `night-` or `dawn-` is of that hour, any other of dusk.

mod bvh;
mod city;
mod cut;
mod hour;
mod noise;
mod picture;
mod sheet;
mod sky;
mod sound;
mod trace;

use city::{rows, Prop, HOUSES_SHOT, PROPS};
use emberline_core::level::{row_size, HOUSES};
use hour::Hour;
use trace::{Image, Shot, Tracer, LEAN};

/// Pixels in a metre of what is run on.
const FINE: f32 = 100.0;

fn picture(name: &str, rays: usize, scale: f32) -> Image {
    let (hour, name) = Hour::of(name);
    let Hour { haze, deep, .. } = hour;
    let (kind, which) = name.split_once('-').unwrap_or((name, ""));
    match kind {
        "sky" => sky::draw(hour, (1600.0 * scale) as usize, (900.0 * scale) as usize),
        "house" => {
            let house = HOUSES.into_iter().find(|house| format!("{house:?}").to_lowercase() == which).expect("a house");
            let scene = city::house(house);
            let [left, top, right, foot] = HOUSES_SHOT;
            let fine = FINE * scale;
            let shot = Shot {
                left: -left,
                top,
                scale: fine,
                wide: ((left + house.width() + right) * fine) as usize,
                high: ((top + foot) * fine) as usize,
                rays,
                shadows: None,
                lean: LEAN,
            };
            let mut image = Tracer { scene: &scene, hour }.draw(shot).brush((2.0 * scale) as i32 + 1);
            image.veil(|_, y| {
                let down = (y as f32 / fine - top).max(0.0) / foot;

                (0.03 + 0.84 * down.powf(1.2), deep.lerp(haze, 0.10))
            });
            // A tall window shows its foot, which is to be lost in the mist and not cut off.
            let (wide, high) = (image.wide, image.high as f32);
            for (nth, pixel) in image.pixels.iter_mut().enumerate() {
                let left = ((high - (nth / wide) as f32) / (high * 0.34)).clamp(0.0, 1.0);
                pixel[3] *= left * left * (3.0 - 2.0 * left);
            }

            image
        }
        "prop" => {
            let prop = PROPS.into_iter().find(|prop| format!("{prop:?}").to_lowercase() == which).expect("a thing");
            let scene = city::prop(prop);
            let [left, top, right, foot] = prop.shot();
            let fine = FINE * 1.2 * scale;
            // It stands on the roof, and its shadow lies there.
            let shadows = Some([city::FRONT - 0.1, city::BACK + 0.4]);
            let shot = Shot { left: -left, top, scale: fine, wide: ((left + right) * fine) as usize, high: ((top + foot) * fine) as usize, rays, shadows, lean: LEAN };

            let mut image = Tracer { scene: &scene, hour }.draw(shot).brush(1);
            // A shadow that goes on beyond the picture is gone before its edge.
            let wide = image.wide;
            for (nth, pixel) in image.pixels.iter_mut().enumerate().filter(|(_, pixel)| pixel[3] < 0.97) {
                let x = (nth % wide) as f32 / wide as f32;
                pixel[3] *= noise::step(0.0, 0.42, x);
            }

            image
        }
        "front" => {
            let scene = city::front(which);
            let fine = 120.0 * scale;
            let shot = Shot { left: -2.6, top: 2.9, scale: fine, wide: (5.4 * fine) as usize, high: (3.1 * fine) as usize, rays, shadows: None, lean: LEAN };
            let mut image = Tracer { scene: &scene, hour }.draw(shot);
            image.veil(|_, _| (0.72, deep * 0.55));

            image.soften(5.5 * scale)
        }
        "crate" => {
            let scene = city::crate_front(which.parse().expect("a number"));
            let fine = 170.0 * scale;
            let shot = Shot { left: -0.26, top: 0.26, scale: fine, wide: (0.52 * fine) as usize, high: (0.52 * fine) as usize, rays, shadows: None, lean: [0.0; 2] };

            Tracer { scene: &scene, hour }.draw(shot).brush(1)
        }
        "row" => {
            let row = rows().into_iter().find(|row| row.name == which).expect("a row");
            let scene = row.scene();
            let wide = if which == "near" { 2560.0 } else { 2048.0 } * scale;
            let fine = wide / row.wide;
            let [top, foot] = row_size(row.wide, row.high);
            let shot = Shot { left: 0.0, top, scale: fine, wide: wide as usize, high: ((top + foot) * fine) as usize, rays, shadows: None, lean: LEAN };
            let mut image = Tracer { scene: &scene, hour }.draw(shot).brush((2.0 * scale) as i32);
            let (least, color) = match which {
                "near" => (0.30, deep.lerp(haze, 0.42)),
                "middle" => (0.48, deep.lerp(haze, 0.78)),
                _ => (0.66, deep.lerp(haze, 0.98)),
            };
            image.veil(|_, y| {
                let down = (y as f32 / fine / (top + foot)).clamp(0.0, 1.0);

                (least + (1.0 - least) * down.powf(2.2) * 0.94, color)
            });
            // It is out of focus, a little.
            let image = image.soften(if which == "near" { 1.5 } else { 0.8 } * scale);

            image
        }
        _ => panic!("there is no {name}"),
    }
}

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["sheet", out, ref files @ ..] => sheet::draw(out, files),
        ["moves", from, out] => cut::moves(from, out),
        ["sounds", out] => sound::all(out),
        ["picture", name, out, rays, scale] => {
            let start = std::time::Instant::now();
            let image = picture(name, rays.parse().expect("a number"), scale.parse().expect("a number"));
            image.save(out);
            println!("{name}: {} x {}, {:.1} s", image.wide, image.high, start.elapsed().as_secs_f32());
        }
        _ => panic!("what to make?"),
    }
}

impl Prop {
    /// How far it is seen to the left, up, to the right and down, with its shadow.
    const fn shot(self) -> [f32; 4] {
        match self {
            Self::Cooler => [2.6, 1.5, 1.4, 0.5],
            Self::Chimney => [2.6, 1.9, 1.1, 0.5],
            Self::Skylight => [2.6, 1.2, 1.9, 0.5],
            Self::Pipe => [4.2, 3.7, 2.2, 0.5],
            Self::Hut => [4.0, 3.9, 2.9, 0.5],
            Self::Tank => [4.0, 5.2, 2.6, 0.5],
            Self::Mast => [2.6, 4.9, 1.8, 0.5],
            Self::Beacon => [4.4, 4.4, 2.6, 0.5],
        }
    }
}
