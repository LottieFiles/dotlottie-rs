//! Scene graph: draw generated shapes and other animations above the loaded
//! animation, on the same canvas.
//!
//! ```text
//! cargo run --example scene
//! ```

use dotlottie_rs::scene::{
    Affine, BlendMode, ColorStop, Error, Gradient, MaskMode, NodeId, Result, Scene, Spread,
    StrokeCap,
};
use dotlottie_rs::{Player, Rgba};
use eframe::egui;
use std::f32::consts::TAU;

mod common;

const EMOJIS: &[u8] = include_bytes!("../assets/animations/dotlottie/v1/emojis.lottie");

// The emojis are 512x512, so one composition unit is one canvas pixel.
const SIZE: f32 = common::CANVAS_SIZE as f32;
const CENTER: f32 = SIZE / 2.0;

const PETALS: usize = 24;
const BLOB_POINTS: usize = 9;

const CAST: [(&str, f32); 9] = [
    ("cool", 1.0),
    ("party", -1.0),
    ("star-eyes", 0.5),
    ("wink", 1.5),
    ("laughing", 1.0),
    ("heart-glasses", -0.5),
    ("thinking", 2.0),
    ("melting", 1.0),
    ("cowboy", -1.5),
];

const BLENDS: [BlendMode; 8] = [
    BlendMode::Normal,
    BlendMode::Multiply,
    BlendMode::Screen,
    BlendMode::Overlay,
    BlendMode::Difference,
    BlendMode::Exclusion,
    BlendMode::Hue,
    BlendMode::Add,
];

struct Card {
    node: NodeId,
    emoji: NodeId,
    speed: f32,
}

enum Demo {
    Procedural {
        blob: NodeId,
        petals: NodeId,
        ring: NodeId,
        arc: NodeId,
    },
    Compositing {
        cards: Vec<Card>,
    },
    Mask {
        lit: NodeId,
        dim: NodeId,
        light: NodeId,
        inverse: bool,
    },
    Blend {
        overlay: NodeId,
        discs: [NodeId; 3],
        mode: usize,
        blur: f32,
    },
}

type Build = fn(&mut Player) -> Result<Demo>;

const DEMOS: &[(&str, Build)] = &[
    ("procedural shapes", procedural),
    ("compositing", compositing),
    ("mask", mask),
    ("blend and blur", blend),
];

fn scene(player: &mut Player) -> Result<&mut Scene> {
    player.scene_mut().ok_or(Error::Renderer)
}

fn stop(offset: f32, color: u32) -> ColorStop {
    ColorStop {
        offset,
        color: Rgba::from(color),
    }
}

fn hue(turn: f32) -> Rgba {
    let [r, g, b] = egui::ecolor::Hsva::new(turn, 0.75, 1.0, 1.0).to_srgb();
    Rgba::new(r, g, b, 255)
}

fn loop_frame(scene: &mut Scene, node: NodeId, seconds: f32, speed: f32) -> Result<()> {
    let progress = (seconds * 1000.0 * speed / scene.duration(node)?).rem_euclid(1.0);
    scene.set_frame(node, progress * (scene.total_frames(node)? - 1.0))
}

// The scene draws above the main animation, so an opaque shape hides it.
fn backdrop(scene: &mut Scene) -> Result<()> {
    let shape = scene.shape()?;
    scene.append_rect(shape, 0.0, 0.0, SIZE, SIZE, 0.0)?;
    scene.set_fill_gradient(
        shape,
        &Gradient::Radial {
            center: [CENTER, CENTER],
            radius: 380.0,
            stops: &[stop(0.0, 0x2b2d5cff), stop(1.0, 0x0d0e1fff)],
            spread: Spread::Pad,
        },
    )?;
    scene.add(scene.root(), shape)
}

fn procedural(player: &mut Player) -> Result<Demo> {
    let scene = scene(player)?;
    backdrop(scene)?;
    let root = scene.root();
    let centered = Affine::translation(CENTER, CENTER);

    let arc = scene.shape()?;
    scene.append_ellipse(arc, 0.0, 0.0, 236.0, 236.0)?;
    scene.set_stroke(arc, 6.0, Rgba::from(0x7df9ffff))?;
    scene.set_stroke_cap(arc, StrokeCap::Round)?;
    scene.set_transform(arc, centered)?;
    scene.add(root, arc)?;

    let petals = scene.group()?;
    for i in 0..PETALS {
        let turn = i as f32 / PETALS as f32;
        let petal = scene.shape()?;
        scene.append_ellipse(petal, 0.0, -196.0, 7.0, 22.0)?;
        scene.set_fill(petal, hue(turn))?;
        scene.set_transform(petal, Affine::rotation(turn * 360.0))?;
        scene.add(petals, petal)?;
    }
    scene.add(root, petals)?;

    let ring = scene.shape()?;
    scene.append_ellipse(ring, 0.0, 0.0, 150.0, 150.0)?;
    scene.set_stroke(ring, 3.0, Rgba::from(0xffffffaa))?;
    scene.set_stroke_cap(ring, StrokeCap::Round)?;
    scene.set_transform(ring, centered)?;
    scene.add(root, ring)?;

    let blob = scene.shape()?;
    scene.set_fill_gradient(
        blob,
        &Gradient::Linear {
            start: [-110.0, -110.0],
            end: [110.0, 110.0],
            stops: &[stop(0.0, 0xff5f9eff), stop(1.0, 0xffb347ff)],
            spread: Spread::Pad,
        },
    )?;
    scene.set_transform(blob, centered)?;
    scene.add(root, blob)?;

    Ok(Demo::Procedural {
        blob,
        petals,
        ring,
        arc,
    })
}

// A closed Catmull-Rom curve through points whose radius changes over time.
fn wobble(scene: &mut Scene, shape: NodeId, seconds: f32) -> Result<()> {
    let point = |i: usize| {
        let i = i % BLOB_POINTS;
        let angle = i as f32 / BLOB_POINTS as f32 * TAU;
        let radius = 96.0 + 22.0 * (seconds * 2.0 + i as f32 * 1.7).sin();
        [angle.cos() * radius, angle.sin() * radius]
    };

    scene.reset_path(shape)?;
    let [x, y] = point(0);
    scene.move_to(shape, x, y)?;
    for i in 0..BLOB_POINTS {
        let (before, from, to, after) = (
            point(i + BLOB_POINTS - 1),
            point(i),
            point(i + 1),
            point(i + 2),
        );
        scene.cubic_to(
            shape,
            [
                from[0] + (to[0] - before[0]) / 6.0,
                from[1] + (to[1] - before[1]) / 6.0,
            ],
            [
                to[0] - (after[0] - from[0]) / 6.0,
                to[1] - (after[1] - from[1]) / 6.0,
            ],
            to,
        )?;
    }
    scene.close(shape)
}

fn compositing(player: &mut Player) -> Result<Demo> {
    backdrop(scene(player)?)?;
    let deck = scene(player)?.group()?;

    let mut cards = Vec::new();
    for (id, speed) in CAST {
        let emoji = player.scene_animation(id)?;
        let scene = scene(player)?;

        let plate = scene.shape()?;
        scene.append_rect(plate, -66.0, -66.0, 132.0, 132.0, 26.0)?;
        scene.set_fill(plate, Rgba::from(0xffffffff))?;

        let (width, height) = scene.animation_size(emoji)?;
        let fit = 112.0 / width.max(height);
        scene.set_transform(
            emoji,
            Affine::translation(-width / 2.0, -height / 2.0).then(Affine::scale(fit, fit)),
        )?;

        let node = scene.group()?;
        scene.add(node, plate)?;
        scene.add(node, emoji)?;
        scene.add(deck, node)?;
        cards.push(Card { node, emoji, speed });
    }

    let scene = scene(player)?;
    scene.add_drop_shadow(deck, Rgba::new(0, 0, 0, 170), 135.0, 10.0, 7.0)?;
    scene.add(scene.root(), deck)?;

    Ok(Demo::Compositing { cards })
}

fn mask(player: &mut Player) -> Result<Demo> {
    backdrop(scene(player)?)?;
    let dim = player.scene_animation("star-eyes")?;
    let lit = player.scene_animation("star-eyes")?;
    let scene = scene(player)?;
    let root = scene.root();

    let (width, height) = scene.animation_size(lit)?;
    let fit = Affine::translation(-width / 2.0, -height / 2.0)
        .then(Affine::scale(0.8, 0.8))
        .then(Affine::translation(CENTER, CENTER));
    scene.set_transform(dim, fit)?;
    scene.set_transform(lit, fit)?;

    let ghost = scene.group()?;
    scene.add_tritone(
        ghost,
        Rgba::from(0x14152eff),
        Rgba::from(0x3d3f73ff),
        Rgba::from(0x8f92c9ff),
        0.0,
    )?;
    scene.add(ghost, dim)?;
    scene.add(root, ghost)?;
    scene.add(root, lit)?;

    // The gradient's alpha gives the light a soft edge.
    let light = scene.shape()?;
    scene.append_ellipse(light, 0.0, 0.0, 130.0, 130.0)?;
    scene.set_fill_gradient(
        light,
        &Gradient::Radial {
            center: [0.0, 0.0],
            radius: 130.0,
            stops: &[stop(0.6, 0xffffffff), stop(1.0, 0xffffff00)],
            spread: Spread::Pad,
        },
    )?;
    scene.set_mask(lit, Some((light, MaskMode::Alpha)))?;

    Ok(Demo::Mask {
        lit,
        dim,
        light,
        inverse: false,
    })
}

fn blend(player: &mut Player) -> Result<Demo> {
    let scene = scene(player)?;

    let overlay = scene.group()?;
    let mut discs = [overlay; 3];
    for (disc, color) in discs.iter_mut().zip([0xff3b6bff, 0x3bff8aff, 0x3b8affff]) {
        *disc = scene.shape()?;
        scene.append_ellipse(*disc, 0.0, 0.0, 110.0, 110.0)?;
        scene.set_fill(*disc, Rgba::from(color))?;
        scene.add(overlay, *disc)?;
    }
    scene.add(scene.root(), overlay)?;

    let mut demo = Demo::Blend {
        overlay,
        discs,
        mode: 0,
        blur: 0.0,
    };
    demo.set_blend(scene, 4, 0.0)?;
    Ok(demo)
}

impl Demo {
    fn update(&self, scene: &mut Scene, seconds: f32, pointer: Option<(f32, f32)>) -> Result<()> {
        match self {
            Demo::Procedural {
                blob,
                petals,
                ring,
                arc,
            } => {
                wobble(scene, *blob, seconds)?;
                scene.set_transform(
                    *petals,
                    Affine::rotation(seconds * 24.0).then(Affine::translation(CENTER, CENTER)),
                )?;
                scene.set_stroke_dash(*ring, &[2.0, 14.0], seconds * 40.0)?;
                let begin = (seconds * 0.35).fract();
                scene.set_trim(*arc, begin, begin + 0.2 + 0.12 * (seconds * 1.3).sin())
            }
            Demo::Compositing { cards } => {
                for (i, card) in cards.iter().enumerate() {
                    let phase = seconds + i as f32;
                    let x = 96.0 + (i % 3) as f32 * 160.0;
                    let y = 96.0 + (i / 3) as f32 * 160.0 + 8.0 * (phase * 2.0).sin();
                    scene.set_transform(
                        card.node,
                        Affine::rotation(5.0 * (phase * 1.3).sin()).then(Affine::translation(x, y)),
                    )?;
                    loop_frame(scene, card.emoji, seconds, card.speed)?;
                }
                Ok(())
            }
            Demo::Mask {
                lit, dim, light, ..
            } => {
                loop_frame(scene, *lit, seconds, 1.0)?;
                loop_frame(scene, *dim, seconds, 1.0)?;
                let (x, y) = pointer.unwrap_or((
                    CENTER + 120.0 * (seconds * 0.9).cos(),
                    CENTER + 120.0 * (seconds * 1.4).sin(),
                ));
                scene.set_transform(*light, Affine::translation(x, y))
            }
            Demo::Blend { discs, .. } => {
                for (i, disc) in discs.iter().enumerate() {
                    let angle = seconds * 0.8 + i as f32 / 3.0 * TAU;
                    scene.set_transform(
                        *disc,
                        Affine::translation(
                            CENTER + 80.0 * angle.cos(),
                            CENTER + 80.0 * angle.sin(),
                        ),
                    )?;
                }
                Ok(())
            }
        }
    }

    fn set_inverse(&mut self, scene: &mut Scene, value: bool) -> Result<()> {
        let Demo::Mask {
            lit,
            light,
            inverse,
            ..
        } = self
        else {
            return Ok(());
        };
        *inverse = value;
        let mode = if value {
            MaskMode::InverseAlpha
        } else {
            MaskMode::Alpha
        };
        scene.set_mask(*lit, Some((*light, mode)))
    }

    fn set_blend(&mut self, scene: &mut Scene, new_mode: usize, new_blur: f32) -> Result<()> {
        let Demo::Blend {
            overlay,
            mode,
            blur,
            ..
        } = self
        else {
            return Ok(());
        };
        *mode = new_mode;
        *blur = new_blur;
        scene.set_blend(*overlay, BLENDS[new_mode])?;
        scene.clear_effects(*overlay)?;
        if new_blur > 0.0 {
            scene.add_blur(*overlay, new_blur)?;
        }
        Ok(())
    }
}

struct App {
    canvas: common::Canvas,
    index: usize,
    demo: Option<Demo>,
    seconds: f32,
    pointer: Option<(f32, f32)>,
    status: String,
}

impl App {
    fn new() -> Self {
        let mut canvas = common::Canvas::new();
        let _ = canvas.player.set_background(Rgba::from(0xffffffff));
        canvas.player.set_autoplay(true);
        canvas.player.set_loop(true);
        canvas
            .player
            .load_dotlottie_data(EMOJIS)
            .expect("Failed to load the emojis");

        let mut app = Self {
            canvas,
            index: 0,
            demo: None,
            seconds: 0.0,
            pointer: None,
            status: String::new(),
        };
        app.select(0);
        app
    }

    fn select(&mut self, index: usize) {
        let player = &mut *self.canvas.player;
        self.index = index;
        if let Some(scene) = player.scene_mut() {
            scene.clear();
        }

        let built = DEMOS[index].1(player);
        // Only the last demo shows the main animation.
        let _ = match built {
            Ok(Demo::Blend { .. }) => player.play(),
            _ => player.pause(),
        };
        self.demo = self.report(built);
    }

    fn report<T>(&mut self, outcome: Result<T>) -> Option<T> {
        self.status = match &outcome {
            Ok(_) => String::new(),
            Err(err) => format!("failed: {err}"),
        };
        outcome.ok()
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        let (Some(demo), Some(scene)) = (&mut self.demo, self.canvas.player.scene_mut()) else {
            return;
        };

        let outcome = match *demo {
            Demo::Procedural { .. } => {
                ui.label("Paths, dashes and trims rebuilt every frame.");
                Ok(())
            }
            Demo::Compositing { .. } => {
                ui.label("Nine animations of one .lottie, each on its own clock.");
                Ok(())
            }
            Demo::Mask { inverse, .. } => {
                let mut value = inverse;
                ui.checkbox(&mut value, "inverse");
                ui.label("Move the pointer over the canvas.");
                if value == inverse {
                    Ok(())
                } else {
                    demo.set_inverse(scene, value)
                }
            }
            Demo::Blend { mode, blur, .. } => {
                let (mut new_mode, mut new_blur) = (mode, blur);
                egui::ComboBox::from_label("blend")
                    .selected_text(format!("{:?}", BLENDS[mode]))
                    .show_ui(ui, |ui| {
                        for (i, blend) in BLENDS.iter().enumerate() {
                            ui.selectable_value(&mut new_mode, i, format!("{blend:?}"));
                        }
                    });
                ui.add(egui::Slider::new(&mut new_blur, 0.0..=20.0).text("blur"));
                if (new_mode, new_blur) == (mode, blur) {
                    Ok(())
                } else {
                    demo.set_blend(scene, new_mode, new_blur)
                }
            }
        };
        self.report(outcome);
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let dt = self.canvas.dt();
        self.seconds += dt / 1000.0;

        if let (Some(demo), Some(scene)) = (&self.demo, self.canvas.player.scene_mut()) {
            let outcome = demo.update(scene, self.seconds, self.pointer);
            self.report(outcome);
        }
        let _ = self.canvas.player.tick(dt);

        egui::Panel::left("demos").show(ui, |ui| {
            ui.heading("Scene graph");
            for (index, (name, _)) in DEMOS.iter().enumerate() {
                if ui.selectable_label(index == self.index, *name).clicked() {
                    self.select(index);
                }
            }
        });

        egui::CentralPanel::default().show(ui, |ui| {
            ui.horizontal(|ui| self.controls(ui));

            let nodes = self.canvas.player.scene().map_or(0, Scene::len);
            ui.label(format!(
                "{nodes} nodes, {dt:.1} ms per frame {}",
                self.status
            ));

            let response = self.canvas.show(ui);
            self.pointer = response
                .hover_pos()
                .map(|pos| common::Canvas::to_canvas(pos, response.rect));
        });
    }
}

fn main() {
    common::run("dotLottie scene graph", App::new());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_demo_builds_and_updates() {
        let mut app = App::new();

        for (index, (name, _)) in DEMOS.iter().enumerate() {
            app.select(index);
            assert_eq!(app.status, "", "{name}");
            let demo = app.demo.as_ref().unwrap();

            for step in 0..4 {
                let scene = app.canvas.player.scene_mut().unwrap();
                demo.update(scene, step as f32 * 0.4, None)
                    .unwrap_or_else(|err| panic!("{name} update: {err}"));
                assert!(app.canvas.player.tick(16.0).unwrap(), "{name}");
            }
        }
    }
}
