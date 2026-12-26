//! A script that logs what it was told, for a page to compare with what it knows itself.

use dotlottie_script::*;

struct System;

impl Script for System {
    fn init(_: Size) -> Self {
        log(&format!("seed {}", seed()));
        let time = now();
        log(&format!("now {} {}", time.seconds, time.utc_offset));

        let text = Text::new();
        let [spaced, alone] = ["a ", "a"].map(|of| {
            text.set_text(of);
            text.measure().width
        });
        let lines = text.metrics();
        let is_measured = spaced > alone && lines.ascent > 0.0 && lines.line_height > lines.ascent;
        log(&format!("a space is measured: {is_measured}"));

        // There is nothing in it to be found.
        let empty = Animation::new();
        let slot = empty.slot("é", SlotKind::Number);
        let is_nothing = slot.is_none() && empty.marker("é").is_none();
        log(&format!("nothing is found: {is_nothing}"));

        Self
    }

    fn update(&mut self, _: f32) {
        log("é");
        panic!();
    }
}

export!(System);
