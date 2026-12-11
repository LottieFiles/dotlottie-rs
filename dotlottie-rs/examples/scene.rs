//! Scene graph: the loaded animation, generated shapes and other animations
//! composed on the same canvas.
//!
//! ```text
//! cargo run --example scene
//! cargo run --example scene --features audio    # to hear the audio demo
//! ```

#[cfg(feature = "audio")]
use dotlottie_rs::scene::SoundId;
use dotlottie_rs::scene::{
    Affine, BlendMode, ColorStop, Error, Gradient, MaskMode, NodeId, Result, Scene, Spread,
    StrokeCap,
};
use dotlottie_rs::{ColorSlot, DotLottieManager, Mode, Player, Rgba, SlotType};
use eframe::egui;
use std::f32::consts::TAU;
use std::ffi::CString;

mod common;

const EMOJIS: &[u8] = include_bytes!("../assets/animations/dotlottie/v1/emojis.lottie");
const THEMED: &[u8] = include_bytes!("../assets/animations/dotlottie/v2/themed.lottie");
const HAPPY_BIRTHDAY: &[u8] =
    include_bytes!("../assets/animations/dotlottie/v2/happy_birthday_audio.lottie");
// The shortest audio file in that .lottie.
#[cfg(feature = "audio")]
const SOUND_EFFECT: &str = "audio_plugin_1773744781684_uzx6h.mp3";

// The emojis are 512x512, so one composition unit is one canvas pixel.
const SIZE: f32 = common::CANVAS_SIZE as f32;
const CENTER: f32 = SIZE / 2.0;

const PETALS: usize = 24;
const MOONS: usize = 8;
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

// The last node has no theme; one of its slots is overridden every frame.
const THEMES: [(&str, Mode); 4] = [
    ("Water", Mode::Forward),
    ("air", Mode::Reverse),
    ("earth", Mode::Bounce),
    ("", Mode::Forward),
];

struct Card {
    node: NodeId,
    emoji: NodeId,
}

enum Demo {
    Main {
        behind: NodeId,
        front: NodeId,
        moons: [NodeId; MOONS],
        porthole: NodeId,
        clipped: bool,
    },
    Procedural {
        blob: NodeId,
        petals: NodeId,
        ring: NodeId,
        arc: NodeId,
    },
    Compositing {
        cards: Vec<Card>,
        paused: bool,
    },
    Themes {
        cycling: NodeId,
    },
    Audio {
        node: NodeId,
        paused: bool,
        speed: f32,
        volume: f32,
        #[cfg(feature = "audio")]
        effect: SoundId,
    },
    Mask {
        lit: NodeId,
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

// Name, the .lottie the player has loaded, and what builds the scene.
const DEMOS: &[(&str, &[u8], Build)] = &[
    ("main animation", EMOJIS, main_animation),
    ("procedural shapes", EMOJIS, procedural),
    ("compositing", EMOJIS, compositing),
    ("themes and slots", EMOJIS, themes),
    ("audio", HAPPY_BIRTHDAY, audio),
    ("mask", EMOJIS, mask),
    ("blend and blur", EMOJIS, blend),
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

fn play_looping(scene: &mut Scene, node: NodeId, mode: Mode, speed: f32) -> Result<()> {
    scene.set_mode(node, mode)?;
    scene.set_speed(node, speed)?;
    scene.set_loop(node, true)?;
    scene.play(node)
}

// Scales an animation node to `side` and centers it on (x, y).
fn fit(scene: &mut Scene, node: NodeId, side: f32, x: f32, y: f32) -> Result<()> {
    let (width, height) = scene.animation_size(node)?;
    let scale = side / width.max(height);
    scene.set_transform(
        node,
        Affine::translation(-width / 2.0, -height / 2.0)
            .then(Affine::scale(scale, scale))
            .then(Affine::translation(x, y)),
    )
}

// A stage for the demos that do not show the main animation.
fn empty_stage(scene: &mut Scene) -> Result<()> {
    scene.set_visible(scene.main(), false)?;
    backdrop(scene)
}

// Drawn below everything, the main animation included.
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
    scene.insert_below(shape, scene.main())
}

// The loaded animation is a node as well: it is moved, clipped and drawn
// between other nodes while the player keeps playing it.
fn main_animation(player: &mut Player) -> Result<Demo> {
    let scene = scene(player)?;
    let (root, main) = (scene.root(), scene.main());
    backdrop(scene)?;

    let behind = scene.group()?;
    scene.insert_below(behind, main)?;
    let front = scene.group()?;
    scene.add(root, front)?;

    let mut moons = [main; MOONS];
    for (i, moon) in moons.iter_mut().enumerate() {
        *moon = scene.shape()?;
        scene.append_ellipse(*moon, 0.0, 0.0, 26.0, 26.0)?;
        scene.set_fill(*moon, hue(i as f32 / MOONS as f32))?;
    }

    // A clip sits in the space of the node's parent, so it stays put while the animation bobs.
    let porthole = scene.shape()?;
    scene.append_ellipse(porthole, CENTER, CENTER, 120.0, 120.0)?;

    Ok(Demo::Main {
        behind,
        front,
        moons,
        porthole,
        clipped: false,
    })
}

fn procedural(player: &mut Player) -> Result<Demo> {
    let scene = scene(player)?;
    empty_stage(scene)?;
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
    empty_stage(scene(player)?)?;
    let deck = scene(player)?.group()?;

    let mut cards = Vec::new();
    for (id, speed) in CAST {
        let emoji = player.scene_animation(id)?;
        let scene = scene(player)?;

        let plate = scene.shape()?;
        scene.append_rect(plate, -66.0, -66.0, 132.0, 132.0, 26.0)?;
        scene.set_fill(plate, Rgba::from(0xffffffff))?;

        fit(scene, emoji, 112.0, 0.0, 0.0)?;
        let mode = if speed < 0.0 {
            Mode::Reverse
        } else {
            Mode::Forward
        };
        play_looping(scene, emoji, mode, speed.abs())?;

        let node = scene.group()?;
        scene.add(node, plate)?;
        scene.add(node, emoji)?;
        scene.add(deck, node)?;
        cards.push(Card { node, emoji });
    }

    let scene = scene(player)?;
    scene.add_drop_shadow(deck, Rgba::new(0, 0, 0, 170), 135.0, 10.0, 7.0)?;
    scene.add(scene.root(), deck)?;

    Ok(Demo::Compositing {
        cards,
        paused: false,
    })
}

// Nodes are not limited to the loaded file: these come from a second .lottie.
fn themes(player: &mut Player) -> Result<Demo> {
    let scene = scene(player)?;
    empty_stage(scene)?;
    let root = scene.root();

    let pack = DotLottieManager::new(THEMED).map_err(|_| Error::InvalidData)?;
    let id = pack.active_animation_id();
    let data = pack
        .get_animation(&id)
        .ok()
        .and_then(|json| CString::new(json).ok())
        .ok_or(Error::InvalidData)?;

    let mut cycling = root;
    for (i, (theme, mode)) in THEMES.into_iter().enumerate() {
        let node = scene.animation(&data, None)?;
        let (x, y) = (
            136.0 + (i % 2) as f32 * 240.0,
            136.0 + (i / 2) as f32 * 240.0,
        );
        fit(scene, node, 230.0, x, y)?;
        if !theme.is_empty() {
            let theme = pack.get_theme(theme).map_err(|_| Error::InvalidData)?;
            scene.set_theme(node, theme.to_slot_types(&id))?;
        }
        play_looping(scene, node, mode, 1.0)?;
        scene.add(root, node)?;
        cycling = node;
    }

    Ok(Demo::Themes { cycling })
}

// A node plays the audio files of the loaded .lottie, on its own clock.
fn audio(player: &mut Player) -> Result<Demo> {
    empty_stage(scene(player)?)?;
    let id = player
        .manifest()
        .and_then(|manifest| manifest.animations.first())
        .map(|animation| animation.id.clone())
        .ok_or(Error::InvalidData)?;
    let node = player.scene_animation(&id)?;

    let scene = scene(player)?;
    fit(scene, node, 440.0, CENTER, CENTER)?;
    play_looping(scene, node, Mode::Forward, 1.0)?;
    scene.add(scene.root(), node)?;

    Ok(Demo::Audio {
        node,
        paused: false,
        speed: 1.0,
        volume: 1.0,
        #[cfg(feature = "audio")]
        effect: player.scene_sound(SOUND_EFFECT)?,
    })
}

fn mask(player: &mut Player) -> Result<Demo> {
    empty_stage(scene(player)?)?;
    let dim = player.scene_animation("star-eyes")?;
    let lit = player.scene_animation("star-eyes")?;
    let scene = scene(player)?;
    let root = scene.root();

    for node in [dim, lit] {
        fit(scene, node, 410.0, CENTER, CENTER)?;
        play_looping(scene, node, Mode::Forward, 1.0)?;
    }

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
            Demo::Main {
                behind,
                front,
                moons,
                ..
            } => {
                scene.set_transform(
                    scene.main(),
                    Affine::translation(-CENTER, -CENTER)
                        .then(Affine::rotation(10.0 * (seconds * 0.9).sin()))
                        .then(Affine::scale(0.6, 0.6))
                        .then(Affine::translation(
                            CENTER,
                            CENTER + 12.0 * (seconds * 1.7).sin(),
                        )),
                )?;
                // Each moon passes in front of the animation, then behind it.
                for (i, moon) in moons.iter().enumerate() {
                    let angle = seconds * 1.2 + i as f32 / MOONS as f32 * TAU;
                    let depth = angle.sin();
                    let scale = 0.8 + 0.35 * depth;
                    scene.set_transform(
                        *moon,
                        Affine::scale(scale, scale).then(Affine::translation(
                            CENTER + 215.0 * angle.cos(),
                            CENTER + 70.0 * depth,
                        )),
                    )?;
                    scene.add(if depth > 0.0 { *front } else { *behind }, *moon)?;
                }
                Ok(())
            }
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
            Demo::Compositing { cards, .. } => {
                for (i, card) in cards.iter().enumerate() {
                    let phase = seconds + i as f32;
                    let x = 96.0 + (i % 3) as f32 * 160.0;
                    let y = 96.0 + (i / 3) as f32 * 160.0 + 8.0 * (phase * 2.0).sin();
                    scene.set_transform(
                        card.node,
                        Affine::rotation(5.0 * (phase * 1.3).sin()).then(Affine::translation(x, y)),
                    )?;
                }
                Ok(())
            }
            Demo::Themes { cycling } => {
                let [r, g, b] =
                    egui::ecolor::Hsva::new(seconds * 0.2 % 1.0, 0.8, 1.0, 1.0).to_rgb();
                scene.set_slot(
                    *cycling,
                    "body-main",
                    SlotType::Color(ColorSlot::new([r, g, b])),
                )
            }
            Demo::Audio { .. } => Ok(()),
            Demo::Mask { light, .. } => {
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

    fn set_clipped(&mut self, scene: &mut Scene, value: bool) -> Result<()> {
        let Demo::Main {
            porthole, clipped, ..
        } = self
        else {
            return Ok(());
        };
        *clipped = value;
        scene.set_clip(scene.main(), value.then_some(*porthole))
    }

    fn set_paused(&mut self, scene: &mut Scene, value: bool) -> Result<()> {
        let Demo::Compositing { cards, paused } = self else {
            return Ok(());
        };
        *paused = value;
        for card in cards {
            if value {
                scene.pause(card.emoji)?;
            } else {
                scene.play(card.emoji)?;
            }
        }
        Ok(())
    }

    fn set_audio(
        &mut self,
        scene: &mut Scene,
        new_paused: bool,
        new_speed: f32,
        new_volume: f32,
    ) -> Result<()> {
        let Demo::Audio {
            node,
            paused,
            speed,
            volume,
            ..
        } = self
        else {
            return Ok(());
        };
        (*paused, *speed, *volume) = (new_paused, new_speed, new_volume);
        scene.set_speed(*node, new_speed)?;
        #[cfg(feature = "audio")]
        scene.set_volume(*node, new_volume)?;
        if new_paused {
            scene.pause(*node)
        } else {
            scene.play(*node)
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
    pack: &'static [u8],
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
            pack: EMOJIS,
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
        let (_, pack, build) = DEMOS[index];
        self.index = index;
        if let Some(scene) = player.scene_mut() {
            scene.clear();
        }
        if !std::ptr::eq(pack, self.pack) && player.load_dotlottie_data(pack).is_ok() {
            self.pack = pack;
        }

        let built = build(player);
        // The player's own animation rests while it is hidden.
        let _ = match built {
            Ok(Demo::Main { .. } | Demo::Blend { .. }) => player.play(),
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
            Demo::Main { clipped, .. } => {
                let mut value = clipped;
                ui.checkbox(&mut value, "clipped");
                if value == clipped {
                    Ok(())
                } else {
                    demo.set_clipped(scene, value)
                }
            }
            Demo::Procedural { .. } => {
                ui.label("Paths, dashes and trims rebuilt every frame.");
                Ok(())
            }
            Demo::Compositing { paused, .. } => {
                let mut value = paused;
                ui.checkbox(&mut value, "paused");
                ui.label("Nine animations of one .lottie, each on its own clock.");
                if value == paused {
                    Ok(())
                } else {
                    demo.set_paused(scene, value)
                }
            }
            Demo::Themes { .. } => {
                ui.label("One animation four times: three themes, and a slot changed every frame.");
                Ok(())
            }
            Demo::Audio {
                paused,
                speed,
                volume,
                #[cfg(feature = "audio")]
                effect,
                ..
            } => {
                let (mut new_paused, mut new_speed, mut new_volume) = (paused, speed, volume);
                ui.checkbox(&mut new_paused, "paused");
                ui.add(egui::Slider::new(&mut new_speed, 0.5..=2.0).text("speed"));
                let volume_slider = egui::Slider::new(&mut new_volume, 0.0..=1.0).text("volume");
                ui.add_enabled(cfg!(feature = "audio"), volume_slider);
                // Fired outside the timeline, at the pitch of the speed slider.
                #[cfg(feature = "audio")]
                let fired = if ui.button("sound effect").clicked() {
                    scene.play_sound(effect, 1.0, new_speed)
                } else {
                    Ok(())
                };
                #[cfg(not(feature = "audio"))]
                let fired = {
                    ui.label("Silent: run with --features audio.");
                    Ok(())
                };
                if (new_paused, new_speed, new_volume) == (paused, speed, volume) {
                    fired
                } else {
                    fired.and(demo.set_audio(scene, new_paused, new_speed, new_volume))
                }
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
            for (index, (name, ..)) in DEMOS.iter().enumerate() {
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

        for (index, (name, ..)) in DEMOS.iter().enumerate() {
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
