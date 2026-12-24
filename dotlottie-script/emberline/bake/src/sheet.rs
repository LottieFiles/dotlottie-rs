//! Moves drawn from the side, one to a row, to choose from.

use tiny_skia::{Color, LineCap, Paint, PathBuilder, Pixmap, Stroke, Transform};

use emberline_core::math::{Quat, Vec3};

use crate::bvh::Bvh;

const FIGURES: usize = 20;
const CELL: f32 = 92.0;
const ROW: f32 = 150.0;
/// Pixels in a metre.
const SCALE: f32 = 58.0;

/// Has what it covers from the start to the end be along x.
pub fn heading(bvh: &Bvh) -> Quat {
    let way = bvh.pose(bvh.frames() - 1).root - bvh.pose(0).root;

    Quat::about(Vec3::Y, way.z.atan2(way.x))
}

pub fn draw(out: &str, files: &[&str]) {
    let mut map = Pixmap::new((CELL * FIGURES as f32) as u32, (ROW * files.len() as f32) as u32).expect("a size");
    map.fill(Color::WHITE);
    for (row, file) in files.iter().enumerate() {
        let bvh = Bvh::parse(&std::fs::read_to_string(file).expect("the file is there"));
        let turn = heading(&bvh);
        let frames = bvh.frames();
        let ground = (row as f32 + 1.0) * ROW - 14.0;
        let first = turn.rotate(bvh.pose(0).root);
        let last = turn.rotate(bvh.pose(frames - 1).root);
        let seconds = frames as f32 * bvh.step;
        let highest = (0..frames).map(|frame| bvh.pose(frame).root.y).fold(0.0, f32::max);
        println!("{row:2} {:32} {seconds:5.2} s {:6.2} m {:5.2} m/s hips to {highest:.2}, every {:.2} s", file.rsplit('/').next().unwrap(), last.x - first.x, (last.x - first.x) / seconds, seconds / FIGURES as f32);
        let mut line = |from: (f32, f32), to: (f32, f32), width: f32, color: [u8; 3]| {
            let mut path = PathBuilder::new();
            path.move_to(from.0, from.1);
            path.line_to(to.0 + 0.01, to.1);
            let mut paint = Paint::default();
            paint.set_color_rgba8(color[0], color[1], color[2], 255);
            paint.anti_alias = true;
            let stroke = Stroke { width, line_cap: LineCap::Round, ..Stroke::default() };
            map.stroke_path(&path.finish().expect("a line"), &paint, &stroke, Transform::identity(), None);
        };
        line((0.0, ground), (CELL * FIGURES as f32, ground), 1.0, [190; 3]);
        for nth in 0..FIGURES {
            let pose = bvh.pose(nth * (frames - 1) / (FIGURES - 1));
            let places: Vec<_> = bvh.places(&pose).into_iter().map(|at| turn.rotate(at)).collect();
            let middle = (nth as f32 + 0.5) * CELL;
            let at = |place: Vec3| (middle + (place.x - places[0].x) * SCALE, ground - place.y * SCALE);
            for (joint, place) in bvh.joints.iter().zip(&places) {
                let Some(parent) = joint.parent else { continue };
                if joint.name.contains("Thumb") || joint.name.contains("Index") {
                    continue;
                }
                let color = match &joint.name {
                    name if name.starts_with("Left") => [40, 110, 230],
                    name if name.starts_with("Right") => [220, 60, 40],
                    _ => [20; 3],
                };
                line(at(places[parent]), at(*place), if joint.name.starts_with("Head") { 9.0 } else { 4.0 }, color);
            }
        }
    }
    map.save_png(out).expect("it is written");
}
