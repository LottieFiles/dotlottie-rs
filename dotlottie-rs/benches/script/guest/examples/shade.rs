//! What a shader costs: a picture that the GPU computes, as large as the stage. Which one is by
//! what there is in `x/`: `marbles.wgsl` follows the light, `lava.wgsl` is as the example of that
//! name, and `boxes.wgsl` is 1,728 boxes in 3D. See `dotlottie-rs/benches/script/GPU.md`.

use dotlottie_script::gpu::{Format, Material, Mesh, Shader, Surface};
use dotlottie_script::*;

/// How many boxes there are on a side.
const BOXES: u32 = 12;
/// For each pixel of the marbles. The one of that name does 1, and 3 more at edges.
const RAYS: f32 = 4.0;

enum Kind {
    Marbles,
    Lava,
    Boxes(Mesh),
}

struct Shade {
    kind: Kind,
    material: Option<Material>,
    surface: Surface,
    dot: Shape,
    stage: Size,
    time: f32,
}

fn boxes() -> Mesh {
    let (mut corners, mut indices) = (Vec::new(), Vec::new());
    for side in 0..6 {
        let (axis, way) = (side / 2, if side % 2 == 0 { 1.0 } else { -1.0 });
        for (u, v) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let (mut at, mut normal) = ([0.0f32; 3], [0.0f32; 3]);
            at[axis] = way;
            at[(axis + 1) % 3] = u;
            at[(axis + 2) % 3] = v;
            normal[axis] = way;
            corners.extend(at.into_iter().chain(normal));
        }
        indices.extend([0, 1, 2, 0, 2, 3].map(|at| side as u32 * 4 + at));
    }

    Mesh::new(&[3, 3], &corners, &indices)
}

impl Script for Shade {
    fn init(stage: Size) -> Self {
        let named = [
            ("marbles.wgsl", Kind::Marbles),
            ("lava.wgsl", Kind::Lava),
            ("boxes.wgsl", Kind::Boxes(boxes())),
        ];
        let loaded = named
            .into_iter()
            .find_map(|(name, kind)| Some((Shader::load(name)?, kind)));
        let (material, kind) = match loaded {
            Some((shader, kind)) => (Some(Material::new(&shader)), kind),
            None => (None, Kind::Lava),
        };
        let surface = Surface::new(stage.width as u32, stage.height as u32, Format::Color);
        let picture = Picture::new();
        picture.show(&surface);
        root().add(&picture);
        // Something of ThorVG's on top.
        let dot = Shape::new();
        dot.ellipse(0.0, 0.0, stage.height * 0.06, stage.height * 0.06)
            .fill(0xFFFFFFC0);
        root().add(&dot);

        Shade {
            kind,
            material,
            surface,
            dot,
            stage,
            time: 0.0,
        }
    }

    fn update(&mut self, delta: f32) {
        self.time += delta;
        let (time, Size { width, height }) = (self.time, self.stage);
        self.dot
            .set_position(width * (0.5 + 0.4 * time.sin()), height * 0.88);
        let Some(material) = &self.material else {
            return;
        };
        match &self.kind {
            Kind::Marbles => {
                let mut values = vec![width, height, 0.42, RAYS];
                values.extend(MARBLES);
                for (nth, ball) in values[24..88].chunks_exact_mut(4).enumerate() {
                    ball[1] += 0.3 * (time * 2.0 + nth as f32).sin().abs();
                }
                material.set_values(&values);
                self.surface.fill(material);
            }
            Kind::Lava => {
                let mut values = vec![width, height, 0.0, 0.0];
                for nth in 0..14 {
                    let phase = nth as f32 * 2.4;
                    let size = 0.0018 + 0.0004 * (nth % 5) as f32;
                    let x = 0.5 + 0.32 * (phase + time * 0.21).sin();
                    let y = 0.5 + 0.45 * (phase * 1.7 + time * 0.4).sin();
                    values.extend([x, y, size, 0.0]);
                }
                material.set_values(&values);
                self.surface.fill(material);
            }
            Kind::Boxes(mesh) => {
                material.set_values(&[width / height, time, BOXES as f32, 0.0]);
                material.set_depth(true);
                self.surface.clear(0x0D0F1AFF);
                self.surface.draw(mesh, material, BOXES * BOXES * BOXES);
            }
        }
    }
}

/// The camera, the balls, their colors and what they turn about.
#[rustfmt::skip]
const MARBLES: [f32; 212] = [
    0.0000, 3.4000, -9.5000, 0.0000,
    0.0137, -0.2378, 0.9712, 0.0000,
    0.9999, 0.0000, -0.0141, 0.0000,
    0.0034, 0.9713, 0.2377, 0.0000,
    0.1364, 1.0325, 0.1704, 5.1618,
    -2.8324, 1.2800, -2.7680, 0.3800,
    -0.8404, 0.4700, -2.7468, 0.4700,
    1.0593, 0.5600, -2.7228, 0.5600,
    3.1089, 1.5500, -2.6595, 0.6500,
    -2.6375, 0.7400, -0.8747, 0.7400,
    -0.9167, 0.8300, -0.7042, 0.8300,
    1.1397, 1.8200, -0.9067, 0.9200,
    3.1156, 1.0100, -0.6777, 1.0100,
    -2.6649, 0.3800, 1.0194, 0.3800,
    -0.8378, 1.3700, 1.2183, 0.4700,
    0.9563, 0.5600, 1.2200, 0.5600,
    2.9127, 0.6500, 1.1193, 0.6500,
    -2.8169, 1.6400, 3.1257, 0.7400,
    -0.6522, 0.8300, 3.1363, 0.8300,
    1.0204, 0.9200, 2.9715, 0.9200,
    3.0676, 1.9100, 2.9768, 1.0100,
    0.6485, 0.6070, 0.5372, 0.0000,
    0.7315, 0.9395, 0.6119, 1.0000,
    0.4661, 0.6253, 0.6912, 2.0000,
    0.7075, 0.6130, 0.6040, 0.0000,
    0.6695, 0.4805, 0.4645, 1.0000,
    0.2622, 0.5254, 0.3229, 2.0000,
    0.5657, 0.6743, 0.3102, 0.0000,
    0.8089, 0.4203, 0.2084, 1.0000,
    0.7929, 0.5915, 0.7500, 2.0000,
    0.2947, 0.5914, 0.2024, 0.0000,
    0.3505, 0.9750, 0.6522, 1.0000,
    0.2419, 0.8155, 0.7606, 2.0000,
    0.3046, 0.7503, 0.9144, 0.0000,
    0.8119, 0.5357, 0.3986, 1.0000,
    0.9096, 0.6470, 0.4812, 2.0000,
    0.3589, 0.4494, 0.9884, 0.0000,
    -0.2903, 0.8594, -0.4209, 0.0000,
    -0.5883, 0.7135, -0.3806, 0.0000,
    -0.2820, 0.9584, -0.0446, 0.0000,
    0.1961, 0.9747, -0.1071, 0.0000,
    -0.1225, 0.8964, 0.4259, 0.0000,
    -0.3777, 0.8914, -0.2505, 0.0000,
    0.3999, 0.8385, 0.3702, 0.0000,
    -0.4467, 0.1349, -0.8845, 0.0000,
    -0.2736, 0.9212, -0.2766, 0.0000,
    0.4755, 0.7333, 0.4860, 0.0000,
    0.4229, 0.6277, -0.6536, 0.0000,
    0.2991, 0.6960, -0.6528, 0.0000,
    -0.4365, 0.8327, 0.3407, 0.0000,
    0.2483, 0.9623, -0.1109, 0.0000,
    0.1593, 0.9633, -0.2162, 0.0000,
    0.5586, 0.7148, 0.4207, 0.0000,
];

export!(Shade);
