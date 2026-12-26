//! The land and the view of it, which shaders make: `land.wgsl` once, and `view.wgsl` for every
//! frame.

use dotlottie_script::{
    gpu::{Format, Material, Shader, Surface},
    has, root, Picture, Size,
};

use super::{camera::Camera, fine::seen, kit::Vec2};

/// Pixels of the map on a side: two to a point each way.
const SIDE: u32 = 2048;
/// Those around it, which are of the other side.
const AROUND: u32 = 2;

/// What `land.wgsl` does, one after the other.
#[derive(Clone, Copy)]
enum Step {
    Ground,
    Grow,
    Shade,
    Paint,
    Halve,
}

pub struct View {
    /// Finds how far the rays of each tile may go at once, draws the picture with one ray a
    /// pixel, then with more of them where they are needed.
    views: [Material; 3],
    /// What each of them draws on.
    pictures: [Surface; 3],
    wide: usize,
    stage: Size,
    picture: Picture,
}

fn map(side: u32, format: Format) -> Surface {
    Surface::new(side + 2 * AROUND, side + 2 * AROUND, format)
}

/// Pixels of a tile on a side, as `view.wgsl` has it.
const TILE: u32 = 8;

fn pictures(wide: usize) -> [Surface; 3] {
    let (wide, high) = (wide as u32, wide as u32 * 9 / 16);

    [
        Surface::new(wide.div_ceil(TILE), high.div_ceil(TILE), Format::Half),
        Surface::new(wide, high, Format::Half),
        Surface::new(wide, high, Format::Color),
    ]
}

/// The land as `view.wgsl` reads it: its heights, and its colors three times.
fn make(shader: &Shader) -> [Surface; 4] {
    let make = Material::new(shader);
    let fill = |to: &Surface, step: Step, side: u32, far: f32| {
        make.set_values(&[step as u8 as f32, side as f32, AROUND as f32, far]);
        to.fill(&make);
    };
    let [bare, grown, mut shade, mut other] = [(); 4].map(|()| map(SIDE, Format::Half));
    fill(&bare, Step::Ground, SIDE, 0.0);
    make.set_surface(0, &bare);
    fill(&grown, Step::Grow, SIDE, 0.0);

    // Twice as far each time, until it is all of the map.
    make.set_surface(0, &grown);
    let mut far = 1024.0 / SIDE as f32;
    while far < 1024.0 {
        fill(&other, Step::Shade, SIDE, far);
        std::mem::swap(&mut shade, &mut other);
        make.set_surface(0, &shade);
        far *= 2.0;
    }

    make.set_surface(0, &grown);
    make.set_surface(1, &shade);
    let fine = map(SIDE, Format::Color);
    fill(&fine, Step::Paint, SIDE, 0.0);
    let halve = |from: &Surface, side: u32| {
        let to = map(side, Format::Color);
        make.set_surface(2, from);
        fill(&to, Step::Halve, side, 0.0);
        to
    };
    let coarse = halve(&fine, SIDE / 2);
    let coarser = halve(&coarse, SIDE / 4);

    [grown, fine, coarse, coarser]
}

impl View {
    /// None if there is no GPU to do it.
    pub fn new(stage: Size) -> Option<Self> {
        let (land, view) = (Shader::load("land.wgsl")?, Shader::load("view.wgsl")?);
        let maps = make(&land);
        let views = [(); 3].map(|()| {
            let view = Material::new(&view);
            for (slot, map) in maps.iter().enumerate() {
                view.set_surface(slot as u32, map);
            }
            view
        });
        let picture = Picture::new();
        picture.set_size(stage.width, stage.height);
        root().add(&picture);
        let wide = seen(stage);
        let view = Self {
            views,
            pictures: pictures(wide),
            wide,
            stage,
            picture,
        };
        view.connect();

        Some(view)
    }

    pub fn stage(&self) -> Size {
        self.stage
    }

    /// How many pixels wide it is.
    pub fn width(&self) -> usize {
        self.wide
    }

    pub fn set_width(&mut self, wide: usize) {
        self.wide = wide;
        self.pictures = pictures(wide);
        self.connect();
    }

    /// Has each step read what the one before it drew, and the last be seen.
    fn connect(&self) {
        for (view, before) in self.views[1..].iter().zip(&self.pictures) {
            view.set_surface(4, before);
        }
        self.picture.show(&self.pictures[2]);
    }

    pub fn paint(&self, camera: Camera, time: f32) {
        let (wide, high) = (self.wide as f32, (self.wide * 9 / 16) as f32);
        let ahead = Vec2::from_angle(camera.heading);
        let mut values = [
            wide,
            high,
            camera.at.x,
            camera.at.y,
            ahead.x,
            ahead.y,
            camera.high,
            high * camera.horizon,
            camera.roll.tan(),
            time,
            SIDE as f32,
            AROUND as f32,
            0.0,
        ];
        for (view, on) in self.views.iter().zip(&self.pictures) {
            view.set_values(&values);
            on.fill(view);
            values[12] += 1.0;
        }
    }
}
