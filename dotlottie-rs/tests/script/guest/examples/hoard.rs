use script_kit::*;

struct Hoard;

impl Script for Hoard {
    fn init(_: Size) -> Self {
        let is_there = Picture::new().load("large");
        log(&format!("a picture is there: {is_there}"));

        Self
    }

    fn update(&mut self, _: f32) {}
}

export!(Hoard);
