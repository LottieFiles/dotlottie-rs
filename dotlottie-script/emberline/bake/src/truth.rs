//! The slow way to draw: every ray goes all of its way, and there are many of them for a pixel.
//! This is what the quick way is to look like.

use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Mutex,
};

use emberline_art::{
    draw::{Area, Image},
    hour::Hour,
    light::Tracer,
    plan::Plan,
    scene::Dice,
};
use emberline_core::math::Vec3;

pub fn draw(plan: &Plan, hour: Hour, area: Area, rays: usize) -> Image {
    let tracer = Tracer { scene: &plan.scene, suns: &plan.suns, hour };
    let mut pixels = vec![[0.0; 4]; area.wide * area.high];
    each(pixels.chunks_mut(area.wide).collect(), |y, row| {
        for (x, pixel) in row.iter_mut().enumerate() {
            *pixel = one(plan, &tracer, area.left + x as i32, area.top + y as i32, rays);
        }
    });

    Image { area, pixels }
}

/// Does something with each, on most cores.
pub fn each<T: Send>(all: Vec<T>, with: impl Fn(usize, &mut T) + Sync) {
    each_with(all, || (), |nth, one, ()| with(nth, one));
}

/// The same with something that each core has for itself.
pub fn each_with<T: Send, S>(all: Vec<T>, own: impl Fn() -> S + Sync, with: impl Fn(usize, &mut T, &mut S) + Sync) {
    let threads = std::thread::available_parallelism().map_or(4, |count| count.get().saturating_sub(2).max(2));
    let (next, all) = (AtomicUsize::new(0), all.into_iter().map(Mutex::new).collect::<Vec<_>>());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                let mut own = own();
                loop {
                    let nth = next.fetch_add(1, Ordering::Relaxed);
                    let Some(one) = all.get(nth) else { break };
                    with(nth, &mut one.lock().expect("one at a time"), &mut own);
                }
            });
        }
    });
}

fn one(plan: &Plan, tracer: &Tracer, x: i32, y: i32, rays: usize) -> [f32; 4] {
    let shot = &plan.shot;
    let mut dice = Dice((y as u64) << 32 ^ (x as u32 as u64) << 8 ^ 0x9E37_79B9);
    dice.roll();
    let way = Vec3::new(-shot.lean[0], -shot.lean[1], -1.0);
    let unit = way.unit();
    let (mut sum, mut there, mut shade) = (Vec3::ZERO, 0.0, 0.0);
    let side = (rays as f32).sqrt().ceil() as usize;
    for nth in 0..side * side {
        let (u, v) = ((nth % side) as f32, (nth / side) as f32);
        let px = (x as f32 + (u + dice.roll()) / side as f32) / shot.scale + shot.left;
        let py = shot.top - (y as f32 + (v + dice.roll()) / side as f32) / shot.scale;
        let from = Vec3::new(px, py, 0.0) - way * 60.0;
        if let Some(light) = tracer.light(from, unit, 4, true, &mut dice) {
            sum += light;
            there += 1.0;
        } else if let Some([near, far]) = shot.shadows {
            // Where the ray meets the ground.
            let at = Vec3::new(px, py, 0.0) + way * (py / shot.lean[1].max(1e-6));
            if (far..near).contains(&at.z) {
                shade += tracer.shade(Vec3::new(at.x, 0.0, at.z), &mut dice);
            }
        }
    }
    let count = (side * side) as f32;
    let (there, shade) = (there / count, shade / count * 0.72);
    let alpha = there + shade;
    if alpha <= 0.0 {
        return [0.0; 4];
    }
    // A shadow is of the violet of the sky.
    let color = (sum * (1.0 / count) + tracer.hour.shade * shade) * (1.0 / alpha);

    [color.x, color.y, color.z, alpha.min(1.0)]
}
