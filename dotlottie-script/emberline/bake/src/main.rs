//! Makes what Emberline has in it, and what to compare it with:
//!
//!     emberline-bake moves <folder of .bvh> <file>
//!     emberline-bake sheet <file.png> <.bvh ...>
//!     emberline-bake picture <name> <file.png> [rays a pixel]
//!     emberline-bake rough <name> <file.png>
//!     emberline-bake sounds <folder>
//!     emberline-bake pack <folder> <file.lottie>
//!
//! The game makes the pictures and the sounds by itself. Here they can be looked at and heard. The
//! rough ones, with pixels twice as large, are for `lottie/i`: what is seen until it has made its own.
//! Without rays a picture is as the game draws it. With them it is as it is to look: the slow way,
//! with that many for each pixel. A name that begins with `night-` or `dawn-` is of that hour, any
//! other of dusk.

mod bvh;
mod cut;
mod pack;
mod sheet;
mod wav;
mod truth;

use std::{sync::atomic::AtomicU64, time::Instant};

use emberline_art::{draw::Area, film::Film, hour::Hour, plan::Kind, sky};
use tiny_skia::{IntSize, Pixmap};

/// How large the parts are that are drawn by themselves.
const PART: usize = 256;

fn picture(name: &str, by: usize, rays: Option<usize>) -> (Vec<u8>, [usize; 2]) {
    let (hour, name) = Hour::of(name);
    let film = Film::default();
    if name == "sky" {
        let [wide, high] = sky::SIZE.map(|side| side / by);
        let mut rows: Vec<Vec<u8>> = vec![Vec::new(); high.div_ceil(16)];
        truth::each(rows.iter_mut().collect(), |nth, row| {
            let area = Area { left: 0, top: nth as i32 * 16, wide, high: (high - nth * 16).min(16) };
            **row = film.bytes(&sky::draw(hour, area, by), area);
        });

        return (rows.concat(), [wide, high]);
    }
    let kind = Kind::all().find(|kind| kind.name() == name).unwrap_or_else(|| panic!("there is no {name}"));
    let plan = kind.plan(by);
    let (wide, high) = (plan.shot.wide, plan.shot.high);
    let whole = Area { left: 0, top: 0, wide, high };
    if let Some(rays) = rays {
        let light = truth::draw(&plan, hour, whole.grown(plan.margin()), rays);

        return (film.bytes(&plan.finish(light, &hour), whole), [wide, high]);
    }
    let spent = AtomicU64::new(0);
    let mut parts: Vec<(Area, Vec<u8>)> = (0..high.div_ceil(PART) * wide.div_ceil(PART))
        .map(|nth| (nth % wide.div_ceil(PART) * PART, nth / wide.div_ceil(PART) * PART))
        .map(|(x, y)| (Area { left: x as i32, top: y as i32, wide: PART.min(wide - x), high: PART.min(high - y) }, Vec::new()))
        .collect();
    truth::each_with(parts.iter_mut().collect(), || plan.sides(), |_, part, sides| {
        let start = Instant::now();
        let light = plan.draw(hour, part.0.grown(plan.margin()), sides);
        part.1 = film.bytes(&plan.finish(light, &hour), part.0);
        spent.fetch_add(start.elapsed().as_micros() as u64, std::sync::atomic::Ordering::Relaxed);
    });
    println!("{name}: {:.2} s of one core", spent.into_inner() as f32 / 1e6);
    let mut bytes = vec![0; wide * high * 4];
    for (area, part) in parts {
        for (nth, row) in part.chunks(area.wide * 4).enumerate() {
            let at = ((area.top as usize + nth) * wide + area.left as usize) * 4;
            bytes[at..at + row.len()].copy_from_slice(row);
        }
    }

    (bytes, [wide, high])
}

fn save((mut bytes, [wide, high]): (Vec<u8>, [usize; 2]), out: &str) {
    // A PNG is saved from colors that are multiplied.
    for pixel in bytes.chunks_mut(4) {
        let alpha = u32::from(pixel[3]);
        pixel[..3].iter_mut().for_each(|part| *part = ((u32::from(*part) * alpha + 127) / 255) as u8);
    }
    let size = IntSize::from_wh(wide as u32, high as u32).expect("it has a size");
    Pixmap::from_vec(bytes, size).expect("as many bytes").save_png(out).expect("it is written");
}

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["sheet", out, ref files @ ..] => sheet::draw(out, files),
        ["moves", from, out] => cut::moves(from, out),
        ["pack", folder, out] => pack::all(folder, out),
        ["sounds", out] => wav::all(out),
        ["picture", name, out] => save(picture(name, 1, None), out),
        ["picture", name, out, rays] => save(picture(name, 1, Some(rays.parse().expect("a number"))), out),
        ["rough", name, out] => save(picture(name, 2, None), out),
        _ => panic!("what to make?"),
    }
}
