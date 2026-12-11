//! The functions the runtime provides, as they cross the boundary.

#[link(wasm_import_module = "dotlottie")]
extern "C" {
    pub fn last_error() -> i32;
    pub fn log(ptr: *const u8, len: usize);
    pub fn emit(ptr: *const u8, len: usize) -> i32;
    pub fn message(ptr: *mut u8, capacity: usize) -> usize;
    pub fn stage_size(out: *mut f32) -> i32;
    pub fn canvas_size(out: *mut f32) -> i32;
    pub fn viewport(out: *mut f32) -> i32;

    pub fn root() -> u32;
    pub fn main() -> u32;
    pub fn group() -> u32;
    pub fn shape() -> u32;
    pub fn animation(ptr: *const u8, len: usize) -> u32;
    pub fn destroy(node: u32) -> i32;
    pub fn destroy_tree(node: u32) -> i32;
    pub fn clear() -> i32;
    pub fn add(parent: u32, child: u32) -> i32;
    pub fn insert_below(child: u32, sibling: u32) -> i32;
    pub fn detach(node: u32) -> i32;

    pub fn set_transform(
        node: u32,
        e11: f32,
        e12: f32,
        e21: f32,
        e22: f32,
        tx: f32,
        ty: f32,
    ) -> i32;
    pub fn set_transforms(
        nodes: *const crate::Node,
        transforms: *const crate::Transform,
        count: usize,
    ) -> i32;
    pub fn set_opacity(node: u32, opacity: f32) -> i32;
    pub fn set_visible(node: u32, visible: u32) -> i32;
    pub fn set_blend(node: u32, mode: u32) -> i32;
    pub fn set_clip(node: u32, clip: u32) -> i32;
    pub fn set_mask(node: u32, mask: u32, mode: u32) -> i32;

    pub fn path_reset(node: u32) -> i32;
    pub fn path_append(
        node: u32,
        commands: *const u8,
        commands_len: usize,
        points: *const f32,
        count: usize,
    ) -> i32;
    pub fn path_rect(node: u32, x: f32, y: f32, width: f32, height: f32, radius: f32) -> i32;
    pub fn path_ellipse(node: u32, cx: f32, cy: f32, rx: f32, ry: f32) -> i32;
    pub fn set_fill(node: u32, color: u32) -> i32;
    pub fn set_fill_gradient(
        node: u32,
        kind: u32,
        spread: u32,
        geometry: *const f32,
        stops: *const crate::Stop,
        count: usize,
    ) -> i32;
    pub fn set_fill_rule(node: u32, even_odd: u32) -> i32;
    pub fn set_stroke(node: u32, width: f32, color: u32) -> i32;
    pub fn set_stroke_gradient(
        node: u32,
        width: f32,
        kind: u32,
        spread: u32,
        geometry: *const f32,
        stops: *const crate::Stop,
        count: usize,
    ) -> i32;
    pub fn set_stroke_cap(node: u32, cap: u32) -> i32;
    pub fn set_stroke_join(node: u32, join: u32, miter_limit: f32) -> i32;
    pub fn set_stroke_dash(node: u32, pattern: *const f32, count: usize, offset: f32) -> i32;
    pub fn set_trim(node: u32, begin: f32, end: f32) -> i32;

    pub fn text() -> u32;
    pub fn set_text(node: u32, ptr: *const u8, len: usize) -> i32;
    pub fn set_font(node: u32, ptr: *const u8, len: usize) -> i32;
    pub fn set_font_size(node: u32, size: f32) -> i32;
    pub fn set_text_align(node: u32, x: f32, y: f32) -> i32;
    pub fn set_text_box(node: u32, width: f32, height: f32, wrap: u32) -> i32;
    pub fn set_text_spacing(node: u32, letter: f32, line: f32) -> i32;
    pub fn set_text_outline(node: u32, width: f32, color: u32) -> i32;
    pub fn set_text_italic(node: u32, shear: f32) -> i32;

    pub fn image(ptr: *const u8, len: usize) -> u32;
    pub fn image_size(node: u32, out: *mut f32) -> i32;
    pub fn set_image_size(node: u32, width: f32, height: f32) -> i32;

    pub fn bounds(node: u32, out: *mut f32) -> i32;
    pub fn contains(node: u32, x: f32, y: f32) -> u32;
    pub fn hit(x: f32, y: f32) -> u32;
    pub fn parent(node: u32) -> u32;

    pub fn clear_effects(node: u32) -> i32;
    pub fn add_blur(node: u32, sigma: f32) -> i32;
    pub fn add_drop_shadow(node: u32, color: u32, angle: f32, distance: f32, sigma: f32) -> i32;
    pub fn add_fill_effect(node: u32, color: u32) -> i32;
    pub fn add_tint(node: u32, black: u32, white: u32, intensity: f32) -> i32;
    pub fn add_tritone(node: u32, shadow: u32, midtone: u32, highlight: u32, blend: f32) -> i32;

    pub fn total_frames(node: u32) -> f32;
    pub fn duration(node: u32) -> f32;
    pub fn animation_size(node: u32, out: *mut f32) -> i32;
    pub fn play(node: u32) -> i32;
    pub fn pause(node: u32) -> i32;
    pub fn stop(node: u32) -> i32;
    pub fn set_frame(node: u32, frame: f32) -> i32;
    pub fn frame(node: u32) -> f32;
    pub fn set_mode(node: u32, mode: u32) -> i32;
    pub fn set_loop(node: u32, looping: u32) -> i32;
    pub fn set_loop_count(node: u32, count: u32) -> i32;
    pub fn set_speed(node: u32, speed: f32) -> i32;
    pub fn set_segment(node: u32, start: f32, end: f32) -> i32;
    pub fn clear_segment(node: u32) -> i32;
    pub fn set_marker(node: u32, ptr: *const u8, len: usize) -> i32;
    pub fn is_playing(node: u32) -> u32;
    pub fn is_complete(node: u32) -> u32;
    pub fn loops(node: u32) -> u32;
    pub fn set_volume(node: u32, volume: f32) -> i32;
    pub fn set_theme(node: u32, ptr: *const u8, len: usize) -> i32;
    pub fn set_slot_color(node: u32, ptr: *const u8, len: usize, color: u32) -> i32;
    pub fn set_slot_scalar(node: u32, ptr: *const u8, len: usize, value: f32) -> i32;
    pub fn set_slot_vector(node: u32, ptr: *const u8, len: usize, x: f32, y: f32) -> i32;
    pub fn reset_slot(node: u32, ptr: *const u8, len: usize) -> i32;
    pub fn reset_slots(node: u32) -> i32;

    pub fn sound(ptr: *const u8, len: usize) -> u32;
    pub fn play_sound(sound: u32, volume: f32, rate: f32) -> i32;
    pub fn stop_sound(sound: u32) -> i32;
    pub fn destroy_sound(sound: u32) -> i32;

    pub fn machine_set_number(name: *const u8, len: usize, value: f32) -> i32;
    pub fn machine_set_boolean(name: *const u8, len: usize, value: u32) -> i32;
    pub fn machine_set_text(name: *const u8, len: usize, text: *const u8, text_len: usize) -> i32;
    pub fn machine_fire(name: *const u8, len: usize) -> i32;

    pub fn worker_count() -> u32;
    pub fn worker_spawn() -> u32;
    pub fn worker_post(worker: u32, ptr: *const u8, len: usize) -> i32;
    pub fn worker_destroy(worker: u32) -> i32;
    pub fn worker_reply(ptr: *const u8, len: usize) -> i32;
}
