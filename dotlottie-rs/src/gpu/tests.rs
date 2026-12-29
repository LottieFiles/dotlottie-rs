use super::some::Gpu;
use super::sys::Raw;
use crate::scene::Scene;
use crate::webgpu::native::bench::{lose, new_device, read};
use crate::Player;

const SIDE: u32 = 16;
const RED: &str =
    "@fragment fn fragment() -> @location(0) vec4f { return vec4f(1.0, 0.0, 0.0, 1.0); }";

struct Tried {
    gpu: Gpu,
    scene: Scene,
    device: Raw,
    _player: Player,
}

impl Tried {
    fn new() -> Self {
        let player = Player::new();
        let device = new_device().expect("there is a GPU");

        Self {
            gpu: Gpu::new(Some(device.clone())),
            scene: Scene::new(Default::default()).unwrap(),
            device,
            _player: player,
        }
    }

    fn surface(&mut self) -> u32 {
        self.gpu.new_surface([SIDE; 2], 0, &self.scene).unwrap()
    }

    fn material(&mut self, code: &str) -> u32 {
        let shader = self.gpu.load_shader("a.wgsl", code.as_bytes()).unwrap();
        self.gpu.new_material(shader.unwrap()).unwrap()
    }

    fn draw(&mut self, at: u32, material: u32, mesh: Option<(u32, u32)>) {
        self.gpu.draw(at, material, mesh, &self.scene).unwrap();
    }

    fn middle(&mut self, at: u32) -> [u8; 4] {
        self.gpu.flush(&self.scene).unwrap();
        let pixels = read(&self.device, self.gpu.texture(at));

        pixels[(SIDE * SIDE / 2 + SIDE / 2) as usize].to_le_bytes()
    }
}

#[test]
fn a_draw_keeps_its_numbers_and_can_read_what_it_draws_on() {
    let mut it = Tried::new();
    let surface = it.surface();
    let red = it.material(RED);
    it.gpu.clear(surface, 0x0000_FFFF).unwrap();
    assert_eq!(it.middle(surface), [0, 0, 255, 255]);
    it.draw(surface, red, None);
    assert_eq!(it.middle(surface), [255, 0, 0, 255]);

    let more = it.material(
        "@group(0) @binding(0) var<uniform> u: vec4f;
        @group(0) @binding(1) var t: texture_2d<f32>;
        @fragment fn fragment(@builtin(position) at: vec4f) -> @location(0) vec4f {
            return textureLoad(t, vec2i(at.xy), 0) + u;
        }",
    );
    it.gpu.clear(surface, 0x0000_00FF).unwrap();
    it.gpu.set_surface(more, 0, surface).unwrap();
    for nth in 0..1100 {
        let red = if nth < 100 { 1.0 / 255.0 } else { 0.0 };
        let values = [red, 0.0, 0.0, 0.0].map(f32::to_le_bytes);
        it.gpu.set_values(more, values.as_flattened()).unwrap();
        it.draw(surface, more, None);
    }
    assert_eq!(it.middle(surface), [100, 0, 0, 255]);
    assert_eq!(it.gpu.said(), [""; 0]);
}

#[test]
fn a_mesh_has_a_front_and_what_is_nearer_covers_the_rest() {
    let mut it = Tried::new();
    let surface = it.surface();
    let corners = [-1.0f32, -1.0, 3.0, -1.0, -1.0, 3.0].map(f32::to_le_bytes);
    let [front, back] = [[0u32, 1, 2], [0, 2, 1]].map(|indices| {
        let indices = indices.map(u32::to_le_bytes);
        let (corners, indices) = (corners.as_flattened(), indices.as_flattened());
        it.gpu.new_mesh(&[2], corners, indices, &it.scene).unwrap()
    });
    let sides = it.material(
        "struct Out { @builtin(position) at: vec4f, @location(0) blue: f32 }
        @group(0) @binding(0) var<uniform> far: vec4f;
        @vertex fn vertex(@location(0) at: vec2f, @builtin(instance_index) nth: u32) -> Out {
            return Out(vec4f(at, far.x, 1.0), f32(nth));
        }
        @fragment fn fragment(in: Out, @builtin(front_facing) is_front: bool)
            -> @location(0) vec4f {
            return vec4f(f32(!is_front), f32(is_front), in.blue, 1.0);
        }",
    );
    it.draw(surface, sides, Some((front, 1)));
    assert_eq!(it.middle(surface), [0, 255, 0, 255]);
    it.draw(surface, sides, Some((back, 2)));
    assert_eq!(it.middle(surface), [255, 0, 255, 255]);

    it.gpu.set_depth(sides, true).unwrap();
    for (mesh, far, want) in [
        (front, 0.5f32, [0, 255]),
        (back, 0.75, [0, 255]),
        (back, 0.25, [255, 0]),
    ] {
        it.gpu.set_values(sides, &far.to_le_bytes()).unwrap();
        it.draw(surface, sides, Some((mesh, 1)));
        if far != 0.5 {
            assert_eq!(it.middle(surface)[..2], want, "{far}");
            it.gpu.set_values(sides, &0.5f32.to_le_bytes()).unwrap();
            it.draw(surface, sides, Some((front, 1)));
        }
    }
    assert_eq!(it.gpu.said(), [""; 0]);
}

#[test]
fn what_has_a_mistake_is_told_once_and_the_rest_is_drawn() {
    let mut it = Tried::new();
    let surface = it.surface();
    let green = |it: &mut Tried| it.gpu.clear(surface, 0x00FF_00FF).unwrap();
    let wrong = [
        "what?",
        "@fragment fn other() {}",
        "enable f16; @fragment fn fragment() -> @location(0) vec4f { return vec4f(); }",
        "@group(1) @binding(0) var<uniform> u: vec4f;
        @fragment fn fragment() -> @location(0) vec4f { return u; }",
        "@group(0) @binding(0) var<uniform> u: array<vec4f, 1025>;
        @fragment fn fragment() -> @location(0) vec4f { return u[1024]; }",
    ];
    for code in wrong {
        let material = it.material(code);
        for _ in 0..3 {
            green(&mut it);
            it.draw(surface, material, None);
            assert_eq!(it.middle(surface), [0, 255, 0, 255], "{code}");
        }
        let said = it.gpu.said();
        assert!(!said.is_empty() && said[0].contains("a.wgsl"), "{said:#?}");
    }
    let red = it.material(RED);
    it.draw(surface, red, None);
    assert_eq!(it.middle(surface), [255, 0, 0, 255]);
}

#[test]
fn a_gpu_that_is_gone_ends_nothing() {
    let mut it = Tried::new();
    let picture = it.scene.reserve().unwrap();
    it.scene.create_picture(picture).unwrap();
    let (red, surface) = (it.material(RED), it.surface());
    it.gpu.show(surface, picture, &mut it.scene).unwrap();
    it.draw(surface, red, None);
    lose(&it.device);
    for _ in 0..3 {
        let (red, other) = (it.material(RED), it.surface());
        let pixels = [0; 4 * (SIDE * SIDE) as usize];
        it.gpu.set_pixels(other, &pixels).unwrap();
        it.gpu.set_surface(red, 0, other).unwrap();
        it.gpu.clear(surface, 0).unwrap();
        it.draw(surface, red, None);
        it.gpu.drop_surface(other);
        it.gpu.flush(&it.scene).unwrap();
    }
}
