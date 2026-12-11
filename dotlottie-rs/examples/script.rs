//! Scripts: WebAssembly modules, kept in a .lottie, that draw and animate
//! through the scene graph.
//!
//! ```text
//! cargo run --example script                       # the bundled scripts
//! cargo run --example script -- game.lottie        # the script a .lottie opens with
//! cargo run --example script --features audio      # to hear their sounds
//! ```
//!
//! The bundled scripts are `dotlottie-script/examples`, built along with this one.

use dotlottie_rs::script::{PointerKind, ScriptEvent};
use eframe::egui;
use std::collections::VecDeque;
use std::ffi::CString;

mod common;

const EMOJIS: &[u8] = include_bytes!("../assets/animations/dotlottie/v1/emojis.lottie");

enum Stage {
    /// An empty stage of this size.
    Blank(u32, u32),
    Lottie(&'static [u8]),
}

struct Demo {
    name: &'static str,
    about: &'static str,
    script: &'static [u8],
    stage: Stage,
}

macro_rules! script {
    ($name:literal) => {
        include_bytes!(concat!(env!("DOTLOTTIE_SCRIPTS"), "/", $name, ".wasm"))
    };
}

const DEMOS: [Demo; 7] = [
    Demo {
        name: "Garden",
        about: "Procedural art. Click to plant another garden.",
        script: script!("garden"),
        stage: Stage::Blank(900, 900),
    },
    Demo {
        name: "Showreel",
        about: "The animations of one file, directed by a script. Click an emoji.",
        script: script!("showreel"),
        stage: Stage::Lottie(EMOJIS),
    },
    Demo {
        name: "Glow catch",
        about: "A game. Catch the fireflies, dodge the embers. Pointer or arrow keys.",
        script: script!("glowcatch"),
        stage: Stage::Blank(600, 600),
    },
    Demo {
        name: "Banner",
        about: "An ad that reports its clicks. Send it a new headline below.",
        script: script!("banner"),
        stage: Stage::Blank(600, 600),
    },
    Demo {
        name: "Wave lab",
        about: "A lesson. Drag the two handles.",
        script: script!("wavelab"),
        stage: Stage::Blank(800, 800),
    },
    Demo {
        name: "Swarm",
        about: "1024 nodes simulated with SIMD and moved in one call.",
        script: script!("swarm"),
        stage: Stage::Blank(600, 600),
    },
    Demo {
        name: "Constellation",
        about: "Gravity between 160 stars, computed on a worker thread.",
        script: script!("constellation"),
        stage: Stage::Blank(600, 600),
    },
];

const LOG_LINES: usize = 8;

struct App {
    canvas: common::Canvas,
    index: Option<usize>,
    about: String,
    log: VecDeque<String>,
    message: String,
    inside: bool,
}

impl App {
    fn new() -> Self {
        let mut app = Self {
            canvas: common::Canvas::new(),
            index: None,
            about: String::new(),
            log: VecDeque::new(),
            message: String::from("Hello from the app."),
            inside: false,
        };
        match std::env::args().nth(1) {
            Some(path) => app.open(std::path::Path::new(&path)),
            None => app.select(0),
        }
        app
    }

    fn note(&mut self, line: String) {
        if self.log.len() == LOG_LINES {
            self.log.pop_front();
        }
        self.log.push_back(line);
    }

    fn select(&mut self, index: usize) {
        let demo = &DEMOS[index];
        let player = &mut self.canvas.player;
        let staged = match demo.stage {
            Stage::Blank(width, height) => {
                let blank = format!(
                    r#"{{"v":"5.7.0","fr":60,"ip":0,"op":60,"w":{width},"h":{height},"layers":[]}}"#
                );
                player.load_animation_data(&CString::new(blank).expect("no NUL in the stage"))
            }
            Stage::Lottie(data) => player.load_dotlottie_data(data),
        };
        let outcome = staged.map_err(|error| error.to_string()).and_then(|()| {
            player
                .script_load_data(demo.script)
                .map_err(|error| error.to_string())
        });
        self.index = Some(index);
        self.about = demo.about.to_owned();
        self.log.clear();
        if let Err(error) = outcome {
            self.note(format!("{}: {error}", demo.name));
        }
    }

    /// Opens a .lottie and runs the script its manifest names.
    fn open(&mut self, path: &std::path::Path) {
        let player = &mut self.canvas.player;
        self.about = common::file_name(path);
        if !common::load_file(player, path) {
            self.note(format!("could not load {}", path.display()));
            return;
        }
        let script = player
            .manifest()
            .and_then(|manifest| manifest.initial.as_ref()?.script.clone());
        let outcome = match script {
            Some(id) => player
                .script_load(&id)
                .map_err(|error| format!("{id}: {error}")),
            None => Err("the file names no script to open with".to_owned()),
        };
        if let Err(error) = outcome {
            self.note(error);
        }
    }

    fn keys(&mut self, ui: &egui::Ui) {
        let events = ui.input(|input| input.events.clone());
        for event in events {
            let egui::Event::Key {
                key,
                pressed,
                repeat: false,
                ..
            } = event
            else {
                continue;
            };
            // Scripts know keys by their web names.
            let name = match key {
                egui::Key::Space => " ".to_owned(),
                key if key.name().len() == 1 => key.name().to_lowercase(),
                key => key.name().to_owned(),
            };
            self.canvas.player.script_key(pressed, &name);
        }
    }

    fn pointer(&mut self, ui: &egui::Ui, response: &egui::Response) {
        let player = &mut self.canvas.player;
        let Some(pos) = response.hover_pos() else {
            if std::mem::take(&mut self.inside) {
                player.script_pointer(PointerKind::Exit, 0.0, 0.0, 0);
            }
            return;
        };
        let (x, y) = common::Canvas::to_canvas(pos, response.rect);
        if !std::mem::replace(&mut self.inside, true) {
            player.script_pointer(PointerKind::Enter, x, y, 0);
        }
        player.script_pointer(PointerKind::Move, x, y, 0);
        let (pressed, released) = ui.input(|input| {
            (
                input.pointer.primary_pressed(),
                input.pointer.primary_released(),
            )
        });
        if pressed {
            player.script_pointer(PointerKind::Down, x, y, 0);
        }
        if released {
            player.script_pointer(PointerKind::Up, x, y, 0);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let dt = self.canvas.dt();
        let _ = self.canvas.player.tick(dt);
        while let Some(event) = self.canvas.player.script_poll_event() {
            self.note(match event {
                ScriptEvent::Message(message) => format!("message: {message}"),
                ScriptEvent::Log(line) => format!("log: {line}"),
                ScriptEvent::Stopped(error) => format!("stopped: {error}"),
                _ => continue,
            });
        }

        egui::Panel::left("scripts").show(ui, |ui| {
            ui.heading("Scripts");
            for (index, demo) in DEMOS.iter().enumerate() {
                let selected = self.index == Some(index);
                if ui.selectable_label(selected, demo.name).clicked() {
                    self.select(index);
                }
            }
        });

        egui::CentralPanel::default().show(ui, |ui| {
            ui.label(&self.about);
            ui.horizontal(|ui| {
                ui.text_edit_singleline(&mut self.message);
                if ui.button("send to script").clicked() {
                    self.canvas.player.script_send(&self.message);
                }
                let nodes = self
                    .canvas
                    .player
                    .scene()
                    .map_or(0, dotlottie_rs::scene::Scene::len);
                ui.label(format!("{nodes} nodes, {dt:.1} ms per frame"));
            });
            for line in &self.log {
                ui.label(line);
            }

            let response = self.canvas.show(ui);
            self.pointer(ui, &response);
            if !ui.ctx().egui_wants_keyboard_input() {
                self.keys(ui);
            }
        });
    }
}

fn main() {
    common::run("dotLottie scripts", App::new());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_script_runs() {
        let mut app = App::new();
        for (index, demo) in DEMOS.iter().enumerate() {
            app.select(index);
            assert!(app.log.is_empty(), "{}: {:?}", demo.name, app.log);
            let player = &mut app.canvas.player;
            player.script_pointer(PointerKind::Down, 256.0, 256.0, 0);
            player.script_pointer(PointerKind::Up, 256.0, 256.0, 0);
            for _ in 0..30 {
                player.tick(16.0).unwrap();
            }
            assert_eq!(player.script_error(), None, "{}", demo.name);
            assert!(player.scene().unwrap().len() > 3, "{}", demo.name);
        }
    }
}
