use dotlottie_rs::scene::{
    Affine, BlendMode, ColorStop, Error, Gradient, MaskMode, NodeId, NodeKind, Scene, Spread,
};
use dotlottie_rs::{ColorSlot, ColorSpace, Mode, Player, Rgba, Segment, SlotType};
use std::collections::BTreeMap;
use std::ffi::CString;

const SIZE: u32 = 200;

const EMPTY: &str = r#"{"v":"5.7.0","fr":30,"ip":0,"op":30,"w":100,"h":100,"layers":[]}"#;

// A 100x100 blue square whose layer opacity goes from 100 to 0.
const FADING_BLUE: &str = r#"{"v":"5.7.0","fr":30,"ip":0,"op":30,"w":100,"h":100,"layers":[{"ty":4,"ip":0,"op":30,"st":0,"ks":{"o":{"a":1,"k":[{"t":0,"s":[100],"i":{"x":[1],"y":[1]},"o":{"x":[0],"y":[0]}},{"t":29,"s":[0]}]},"p":{"a":0,"k":[50,50]},"a":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},"r":{"a":0,"k":0}},"shapes":[{"ty":"rc","p":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},"r":{"a":0,"k":0}},{"ty":"fl","c":{"a":0,"k":[0,0,1,1]},"o":{"a":0,"k":100}}]}]}"#;

// A 100x100 blue square whose fill color is the slot "fill".
const SLOTTED_BLUE: &str = r#"{"v":"5.7.0","fr":30,"ip":0,"op":30,"w":100,"h":100,"layers":[{"ty":4,"ip":0,"op":30,"st":0,"ks":{"o":{"a":0,"k":100},"p":{"a":0,"k":[50,50]},"a":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},"r":{"a":0,"k":0}},"shapes":[{"ty":"rc","p":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},"r":{"a":0,"k":0}},{"ty":"fl","c":{"a":0,"k":[0,0,1],"sid":"fill"},"o":{"a":0,"k":100}}]}],"slots":{"fill":{"p":{"a":0,"k":[0,0,1]}}}}"#;

const RED: Rgba = Rgba::new(255, 0, 0, 255);
const GREEN: Rgba = Rgba::new(0, 255, 0, 255);
const BLUE: Rgba = Rgba::new(0, 0, 255, 255);
const WHITE: Rgba = Rgba::new(255, 255, 255, 255);

struct Stage {
    player: Player,
    buffer: Vec<u32>,
}

impl Stage {
    /// A 200x200 canvas over a 100x100 composition: one unit is two pixels.
    fn new() -> Self {
        let mut player = Player::new();
        let mut buffer = vec![0u32; (SIZE * SIZE) as usize];
        player
            .set_sw_target(&mut buffer, SIZE, SIZE, SIZE, ColorSpace::ABGR8888)
            .unwrap();
        player
            .load_animation_data(&CString::new(EMPTY).unwrap())
            .unwrap();
        Self { player, buffer }
    }

    fn scene(&mut self) -> &mut Scene {
        self.player.scene_mut().unwrap()
    }

    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Rgba) -> NodeId {
        let scene = self.scene();
        let shape = scene.shape().unwrap();
        scene.append_rect(shape, x, y, w, h, 0.0).unwrap();
        scene.set_fill(shape, color).unwrap();
        shape
    }

    fn show(&mut self, node: NodeId) {
        let root = self.scene().root();
        self.scene().add(root, node).unwrap();
    }

    /// The pixel at a composition point, as (r, g, b, a).
    fn pixel(&mut self, x: f32, y: f32) -> (u8, u8, u8, u8) {
        let _ = self.player.render();
        let (px, py) = ((x * 2.0) as u32, (y * 2.0) as u32);
        let p = self.buffer[(py * SIZE + px) as usize];
        (p as u8, (p >> 8) as u8, (p >> 16) as u8, (p >> 24) as u8)
    }
}

const CLEAR: (u8, u8, u8, u8) = (0, 0, 0, 0);
const RED_PX: (u8, u8, u8, u8) = (255, 0, 0, 255);
const GREEN_PX: (u8, u8, u8, u8) = (0, 255, 0, 255);
const BLUE_PX: (u8, u8, u8, u8) = (0, 0, 255, 255);

#[test]
fn shape_is_drawn_in_composition_units() {
    let mut stage = Stage::new();
    let rect = stage.rect(10.0, 10.0, 20.0, 20.0, RED);
    assert_eq!(stage.pixel(20.0, 20.0), CLEAR);

    stage.show(rect);
    assert_eq!(stage.pixel(20.0, 20.0), RED_PX);
    assert_eq!(stage.pixel(5.0, 5.0), CLEAR);
    assert_eq!(stage.pixel(35.0, 35.0), CLEAR);
}

#[test]
fn children_draw_in_order_and_can_be_reordered() {
    let mut stage = Stage::new();
    let red = stage.rect(10.0, 10.0, 40.0, 40.0, RED);
    let green = stage.rect(30.0, 30.0, 40.0, 40.0, GREEN);
    stage.show(red);
    stage.show(green);
    assert_eq!(stage.pixel(40.0, 40.0), GREEN_PX);

    stage.scene().insert_below(green, red).unwrap();
    assert_eq!(stage.pixel(40.0, 40.0), RED_PX);
    assert_eq!(stage.pixel(60.0, 60.0), GREEN_PX);

    stage.scene().detach(red).unwrap();
    assert_eq!(stage.pixel(40.0, 40.0), GREEN_PX);
    assert_eq!(stage.pixel(20.0, 20.0), CLEAR);
}

#[test]
fn group_transform_opacity_and_visibility_apply_to_children() {
    let mut stage = Stage::new();
    let rect = stage.rect(0.0, 0.0, 10.0, 10.0, RED);
    let group = stage.scene().group().unwrap();
    stage.scene().add(group, rect).unwrap();
    stage.show(group);

    let moved = Affine::scale(2.0, 2.0).then(Affine::translation(50.0, 50.0));
    stage.scene().set_transform(group, moved).unwrap();
    assert_eq!(stage.pixel(5.0, 5.0), CLEAR);
    assert_eq!(stage.pixel(60.0, 60.0), RED_PX);
    assert_eq!(stage.pixel(75.0, 75.0), CLEAR);

    stage.scene().set_opacity(group, 0.5).unwrap();
    let (r, _, _, a) = stage.pixel(60.0, 60.0);
    assert!((120..=135).contains(&a), "alpha {a}");
    assert!((120..=135).contains(&r), "premultiplied red {r}");

    stage.scene().set_visible(group, false).unwrap();
    assert_eq!(stage.pixel(60.0, 60.0), CLEAR);
}

#[test]
fn clip_restricts_a_node_to_a_shape() {
    let mut stage = Stage::new();
    let big = stage.rect(0.0, 0.0, 100.0, 100.0, RED);
    let window = stage.rect(40.0, 40.0, 20.0, 20.0, WHITE);
    stage.show(big);
    stage.scene().set_clip(big, Some(window)).unwrap();
    assert_eq!(stage.pixel(50.0, 50.0), RED_PX);
    assert_eq!(stage.pixel(20.0, 20.0), CLEAR);

    let root = stage.scene().root();
    assert_eq!(stage.scene().add(root, window), Err(Error::InUse));

    stage.scene().set_clip(big, None).unwrap();
    assert_eq!(stage.pixel(20.0, 20.0), RED_PX);
    stage.scene().add(root, window).unwrap();
}

#[test]
fn mask_shows_a_node_through_another() {
    let mut stage = Stage::new();
    let big = stage.rect(0.0, 0.0, 100.0, 100.0, RED);
    let window = stage.rect(40.0, 40.0, 20.0, 20.0, WHITE);
    stage.show(big);

    stage
        .scene()
        .set_mask(big, Some((window, MaskMode::Alpha)))
        .unwrap();
    assert_eq!(stage.pixel(50.0, 50.0), RED_PX);
    assert_eq!(stage.pixel(20.0, 20.0), CLEAR);

    stage
        .scene()
        .set_mask(big, Some((window, MaskMode::InverseAlpha)))
        .unwrap();
    assert_eq!(stage.pixel(50.0, 50.0), CLEAR);
    assert_eq!(stage.pixel(20.0, 20.0), RED_PX);

    stage.scene().destroy(window).unwrap();
    assert_eq!(stage.pixel(50.0, 50.0), RED_PX);
}

#[test]
fn gradient_stroke_and_blend() {
    let mut stage = Stage::new();
    let shape = stage.rect(0.0, 0.0, 100.0, 50.0, WHITE);
    let stops = [
        ColorStop {
            offset: 0.0,
            color: RED,
        },
        ColorStop {
            offset: 1.0,
            color: BLUE,
        },
    ];
    stage
        .scene()
        .set_fill_gradient(
            shape,
            &Gradient::Linear {
                start: [0.0, 0.0],
                end: [100.0, 0.0],
                stops: &stops,
                spread: Spread::Pad,
            },
        )
        .unwrap();
    stage.show(shape);
    let (left_r, _, left_b, _) = stage.pixel(2.0, 25.0);
    let (right_r, _, right_b, _) = stage.pixel(98.0, 25.0);
    assert!(left_r > 240 && left_b < 15, "left {left_r} {left_b}");
    assert!(right_b > 240 && right_r < 15, "right {right_r} {right_b}");

    let line = stage.scene().shape().unwrap();
    stage.scene().move_to(line, 10.0, 80.0).unwrap();
    stage.scene().line_to(line, 90.0, 80.0).unwrap();
    stage.scene().set_stroke(line, 10.0, GREEN).unwrap();
    stage.show(line);
    assert_eq!(stage.pixel(50.0, 80.0), GREEN_PX);
    assert_eq!(stage.pixel(50.0, 90.0), CLEAR);

    let over = stage.rect(40.0, 75.0, 20.0, 10.0, RED);
    stage.scene().set_blend(over, BlendMode::Add).unwrap();
    stage.show(over);
    assert_eq!(stage.pixel(50.0, 80.0), (255, 255, 0, 255));
}

#[test]
fn blur_spreads_a_group_past_its_shape() {
    let mut stage = Stage::new();
    let rect = stage.rect(40.0, 40.0, 20.0, 20.0, RED);
    let group = stage.scene().group().unwrap();
    stage.scene().add(group, rect).unwrap();
    stage.show(group);
    assert_eq!(stage.pixel(37.0, 50.0), CLEAR);

    stage.scene().add_blur(group, 4.0).unwrap();
    assert_ne!(stage.pixel(37.0, 50.0), CLEAR);

    stage.scene().clear_effects(group).unwrap();
    assert_eq!(stage.pixel(37.0, 50.0), CLEAR);

    for _ in 0..8 {
        stage.scene().add_blur(group, 1.0).unwrap();
    }
    assert_eq!(stage.scene().add_blur(group, 1.0), Err(Error::LimitReached));
    assert_eq!(stage.scene().add_blur(rect, 1.0), Err(Error::WrongKind));
}

#[test]
fn animation_node_plays_by_frame_and_composes_with_shapes() {
    let mut stage = Stage::new();
    let data = CString::new(FADING_BLUE).unwrap();
    let animation = stage.scene().animation(&data, None).unwrap();
    assert_eq!(stage.scene().kind(animation), Ok(NodeKind::Animation));
    assert_eq!(stage.scene().total_frames(animation), Ok(30.0));
    assert_eq!(stage.scene().duration(animation), Ok(1000.0));
    assert_eq!(stage.scene().animation_size(animation), Ok((100.0, 100.0)));

    stage.show(animation);
    assert_eq!(stage.pixel(50.0, 50.0), BLUE_PX);

    let half = Affine::scale(0.5, 0.5).then(Affine::translation(50.0, 0.0));
    stage.scene().set_transform(animation, half).unwrap();
    assert_eq!(stage.pixel(25.0, 25.0), CLEAR);
    assert_eq!(stage.pixel(75.0, 25.0), BLUE_PX);

    let window = stage.rect(60.0, 10.0, 10.0, 10.0, WHITE);
    stage
        .scene()
        .set_mask(animation, Some((window, MaskMode::Alpha)))
        .unwrap();
    assert_eq!(stage.pixel(65.0, 15.0), BLUE_PX);
    assert_eq!(stage.pixel(90.0, 40.0), CLEAR);

    stage.scene().set_frame(animation, 29.0).unwrap();
    assert_eq!(stage.pixel(65.0, 15.0), CLEAR);
    stage.scene().set_frame(animation, 29.0).unwrap();
    stage.scene().set_frame(animation, 1000.0).unwrap();

    let bad = CString::new("not json").unwrap();
    assert_eq!(stage.scene().animation(&bad, None), Err(Error::InvalidData));
    assert_eq!(stage.scene().set_frame(window, 0.0), Err(Error::WrongKind));
}

#[test]
fn handles_are_checked() {
    let mut stage = Stage::new();
    let root = stage.scene().root();
    let group = stage.scene().group().unwrap();
    let inner = stage.scene().group().unwrap();
    let shape = stage.scene().shape().unwrap();
    assert_eq!(stage.scene().len(), 4);

    assert_eq!(stage.scene().add(shape, group), Err(Error::WrongKind));
    assert_eq!(
        stage.scene().move_to(group, 0.0, 0.0),
        Err(Error::WrongKind)
    );
    assert_eq!(
        stage.scene().move_to(shape, f32::NAN, 0.0),
        Err(Error::InvalidArgument)
    );
    assert_eq!(
        stage.scene().set_clip(shape, Some(group)),
        Err(Error::WrongKind)
    );

    stage.scene().add(group, inner).unwrap();
    assert_eq!(stage.scene().add(inner, group), Err(Error::Cycle));
    assert_eq!(stage.scene().add(group, group), Err(Error::Cycle));
    assert_eq!(
        stage
            .scene()
            .set_mask(inner, Some((group, MaskMode::Alpha))),
        Err(Error::Cycle)
    );

    assert_eq!(stage.scene().destroy(root), Err(Error::InvalidArgument));
    assert_eq!(stage.scene().detach(root), Err(Error::InvalidArgument));
    assert_eq!(stage.scene().add(group, root), Err(Error::InvalidArgument));

    stage.scene().add(root, shape).unwrap();
    assert_eq!(
        stage
            .scene()
            .set_mask(group, Some((shape, MaskMode::Alpha))),
        Err(Error::InUse)
    );

    stage.scene().destroy(shape).unwrap();
    assert_eq!(stage.scene().set_fill(shape, RED), Err(Error::InvalidNode));
    assert_eq!(stage.scene().destroy(shape), Err(Error::InvalidNode));

    let reused = stage.scene().shape().unwrap();
    assert_ne!(reused, shape);
    assert_eq!(stage.scene().set_fill(shape, RED), Err(Error::InvalidNode));
    stage.scene().set_fill(reused, RED).unwrap();
    assert_eq!(
        stage.scene().set_fill(NodeId::from_bits(0xFFFF_FFFF), RED),
        Err(Error::InvalidNode)
    );
}

#[test]
fn destroying_a_group_keeps_its_children() {
    let mut stage = Stage::new();
    let rect = stage.rect(10.0, 10.0, 20.0, 20.0, RED);
    let group = stage.scene().group().unwrap();
    stage.scene().add(group, rect).unwrap();
    stage.show(group);
    assert_eq!(stage.pixel(20.0, 20.0), RED_PX);

    stage.scene().destroy(group).unwrap();
    assert_eq!(stage.pixel(20.0, 20.0), CLEAR);

    stage.show(rect);
    assert_eq!(stage.pixel(20.0, 20.0), RED_PX);

    stage.scene().clear();
    assert!(stage.scene().is_empty());
    assert_eq!(stage.pixel(20.0, 20.0), CLEAR);
    assert_eq!(stage.scene().set_fill(rect, RED), Err(Error::InvalidNode));
}

#[test]
fn nesting_and_path_size_are_bounded() {
    let mut stage = Stage::new();
    let mut parent = stage.scene().root();
    let mut result = Ok(());
    let mut depth = 0;
    while result.is_ok() && depth < 200 {
        let group = stage.scene().group().unwrap();
        result = stage.scene().add(parent, group);
        parent = group;
        depth += 1;
    }
    assert_eq!(result, Err(Error::LimitReached));
    assert_eq!(depth, 64);

    let shape = stage.scene().shape().unwrap();
    let mut result = Ok(());
    let mut calls = 0;
    while result.is_ok() && calls < 100_000 {
        result = stage.scene().line_to(shape, 1.0, 1.0);
        calls += 1;
    }
    assert_eq!(result, Err(Error::LimitReached));
    stage.scene().reset_path(shape).unwrap();
    stage.scene().move_to(shape, 0.0, 0.0).unwrap();
}

#[test]
fn a_scene_change_makes_the_next_tick_draw() {
    let mut stage = Stage::new();
    let _ = stage.player.render();
    assert_eq!(stage.player.tick(0.0), Ok(false));

    let rect = stage.rect(10.0, 10.0, 20.0, 20.0, RED);
    stage.show(rect);
    assert_eq!(stage.player.tick(0.0), Ok(true));
    assert_eq!(stage.player.tick(0.0), Ok(false));
    assert_eq!(stage.pixel(20.0, 20.0), RED_PX);
}

#[test]
fn the_scene_survives_loading_another_animation_and_a_resize() {
    let mut stage = Stage::new();
    let rect = stage.rect(10.0, 10.0, 20.0, 20.0, RED);
    stage.show(rect);
    assert_eq!(stage.pixel(20.0, 20.0), RED_PX);

    stage
        .player
        .load_animation_data(&CString::new(FADING_BLUE).unwrap())
        .unwrap();
    assert_eq!(stage.pixel(20.0, 20.0), RED_PX);
    assert_eq!(stage.pixel(60.0, 60.0), BLUE_PX);

    let mut small = vec![0u32; 100 * 100];
    stage
        .player
        .set_sw_target(&mut small, 100, 100, 100, ColorSpace::ABGR8888)
        .unwrap();
    let _ = stage.player.render();
    assert_eq!(small[20 * 100 + 20], 0xFF00_00FF);
    assert_eq!(small[5 * 100 + 5], 0xFFFF_0000);
}

#[test]
fn animations_of_a_dotlottie_become_nodes() {
    let mut player = Player::new();
    let mut buffer = vec![0u32; (SIZE * SIZE) as usize];
    player
        .set_sw_target(&mut buffer, SIZE, SIZE, SIZE, ColorSpace::ABGR8888)
        .unwrap();
    let file = std::fs::read("assets/animations/dotlottie/v2/multi_anim_theme.lottie").unwrap();
    player.load_dotlottie_data(&file).unwrap();

    let ids: Vec<String> = player
        .manifest()
        .unwrap()
        .animations
        .iter()
        .map(|a| a.id.clone())
        .collect();
    assert!(ids.len() >= 2);

    let mut nodes = Vec::new();
    for id in &ids {
        nodes.push(player.scene_animation(id).unwrap());
    }
    assert_eq!(player.scene_animation("missing"), Err(Error::InvalidData));

    let scene = player.scene_mut().unwrap();
    let root = scene.root();
    for (i, &node) in nodes.iter().enumerate() {
        assert!(scene.total_frames(node).unwrap() > 0.0);
        scene
            .set_transform(
                node,
                Affine::scale(0.25, 0.25).then(Affine::translation(i as f32 * 40.0, 0.0)),
            )
            .unwrap();
        scene.add(root, node).unwrap();
        scene.set_frame(node, 10.0).unwrap();
    }
    assert!(player.render().is_ok());
}

#[test]
fn animation_nodes_play_on_their_own_clocks() {
    let mut stage = Stage::new();
    let data = CString::new(FADING_BLUE).unwrap();
    let fast = stage.scene().animation(&data, None).unwrap();
    let idle = stage.scene().animation(&data, None).unwrap();
    stage.show(fast);

    let scene = stage.scene();
    scene.set_speed(fast, 2.0).unwrap();
    scene.play(fast).unwrap();
    assert_eq!(stage.player.tick(250.0), Ok(true));
    let scene = stage.scene();
    assert_eq!((scene.frame(fast), scene.frame(idle)), (Ok(15.0), Ok(0.0)));
    assert_eq!(scene.is_playing(fast), Ok(true));
    assert_eq!(scene.is_playing(idle), Ok(false));

    assert_eq!(stage.player.tick(1000.0), Ok(true));
    let scene = stage.scene();
    assert_eq!(scene.frame(fast), Ok(29.0));
    assert_eq!(scene.is_complete(fast), Ok(true));
    assert_eq!(scene.is_playing(fast), Ok(false));
    assert_eq!(stage.pixel(50.0, 50.0), CLEAR);
    assert_eq!(stage.player.tick(100.0), Ok(false));

    stage.scene().play(fast).unwrap();
    assert_eq!(stage.scene().frame(fast), Ok(0.0));
    assert_eq!(stage.pixel(50.0, 50.0), BLUE_PX);

    stage.scene().destroy(fast).unwrap();
    assert_eq!(stage.player.tick(100.0), Ok(true));
    assert_eq!(stage.scene().play(fast), Err(Error::InvalidNode));
}

#[test]
fn animation_node_mode_loop_and_segment() {
    let mut stage = Stage::new();
    let data = CString::new(FADING_BLUE).unwrap();
    let node = stage.scene().animation(&data, None).unwrap();
    let scene = stage.scene();

    scene.set_mode(node, Mode::Reverse).unwrap();
    assert_eq!(scene.frame(node), Ok(29.0));
    let segment = Segment {
        start: 10.0,
        end: 20.0,
    };
    scene.set_segment(node, Some(segment)).unwrap();
    assert_eq!(scene.frame(node), Ok(20.0));
    scene.set_loop(node, true).unwrap();
    scene.play(node).unwrap();

    let _ = stage.player.tick(200.0);
    assert_eq!(stage.scene().frame(node), Ok(14.0));
    let _ = stage.player.tick(200.0);
    let scene = stage.scene();
    assert_eq!((scene.frame(node), scene.loops(node)), (Ok(10.0), Ok(1)));
    let _ = stage.player.tick(100.0);
    assert_eq!(stage.scene().frame(node), Ok(17.0));

    let scene = stage.scene();
    scene.stop(node).unwrap();
    assert_eq!((scene.frame(node), scene.loops(node)), (Ok(20.0), Ok(0)));
    assert_eq!(scene.is_playing(node), Ok(false));
    scene.set_frame(node, 0.0).unwrap();
    assert_eq!(scene.frame(node), Ok(10.0));

    for (start, end) in [(5.0, 5.0), (-1.0, 5.0), (5.0, 30.0), (f32::NAN, 5.0)] {
        assert_eq!(
            scene.set_segment(node, Some(Segment { start, end })),
            Err(Error::InvalidArgument)
        );
    }
    assert_eq!(scene.set_speed(node, 0.0), Err(Error::InvalidArgument));
    let root = scene.root();
    assert_eq!(scene.play(root), Err(Error::WrongKind));
}

fn color(rgb: [f32; 3]) -> SlotType {
    SlotType::Color(ColorSlot::new(rgb))
}

#[test]
fn slots_and_theme_are_per_animation_node() {
    let mut stage = Stage::new();
    let data = CString::new(SLOTTED_BLUE).unwrap();
    let left = stage.scene().animation(&data, None).unwrap();
    let right = stage.scene().animation(&data, None).unwrap();
    let half = Affine::scale(0.5, 0.5);
    stage.scene().set_transform(left, half).unwrap();
    stage
        .scene()
        .set_transform(right, half.then(Affine::translation(50.0, 0.0)))
        .unwrap();
    stage.show(left);
    stage.show(right);
    assert_eq!(stage.pixel(25.0, 25.0), BLUE_PX);

    let green = BTreeMap::from([("fill".to_string(), color([0.0, 1.0, 0.0]))]);
    stage.scene().set_theme(left, green).unwrap();
    assert_eq!(stage.pixel(25.0, 25.0), GREEN_PX);
    assert_eq!(stage.pixel(75.0, 25.0), BLUE_PX);

    let red = color([1.0, 0.0, 0.0]);
    stage.scene().set_slot(left, "fill", red.clone()).unwrap();
    stage.scene().set_slot(left, "missing", red).unwrap();
    assert_eq!(stage.pixel(25.0, 25.0), RED_PX);

    stage.scene().set_theme(left, BTreeMap::new()).unwrap();
    assert_eq!(stage.pixel(25.0, 25.0), RED_PX);
    stage.scene().reset_slot(left, "fill").unwrap();
    assert_eq!(stage.pixel(25.0, 25.0), BLUE_PX);

    let scene = stage.scene();
    scene
        .set_slot(right, "fill", color([1.0, 0.0, 0.0]))
        .unwrap();
    scene.reset_slots(right).unwrap();
    assert_eq!(stage.player.tick(0.0), Ok(true));
    assert_eq!(stage.pixel(75.0, 25.0), BLUE_PX);

    let shape = stage.rect(0.0, 0.0, 1.0, 1.0, RED);
    assert_eq!(
        stage.scene().set_slot(shape, "fill", color([0.0; 3])),
        Err(Error::WrongKind)
    );
}

#[test]
fn themes_of_a_dotlottie_apply_to_one_node() {
    let mut player = Player::new();
    let mut buffer = vec![0u32; (SIZE * SIZE) as usize];
    player
        .set_sw_target(&mut buffer, SIZE, SIZE, SIZE, ColorSpace::ABGR8888)
        .unwrap();
    let file = std::fs::read("assets/animations/dotlottie/v2/multi_anim_theme.lottie").unwrap();
    player.load_dotlottie_data(&file).unwrap();

    // The rect is centered on (256, 96) of a 512 composition; the copy sits 250 lower.
    let (themed, plain) = (
        player.scene_animation("rect").unwrap(),
        player.scene_animation("rect").unwrap(),
    );
    let scene = player.scene_mut().unwrap();
    let root = scene.root();
    scene.add(root, themed).unwrap();
    scene.add(root, plain).unwrap();
    scene
        .set_transform(plain, Affine::translation(0.0, 250.0))
        .unwrap();

    let pixels = |player: &mut Player, buffer: &[u32]| {
        player.render().unwrap();
        let at = |y: usize| buffer[y * SIZE as usize + 100] & 0x00FF_FFFF;
        (at(37), at(135))
    };
    let gray = pixels(&mut player, &buffer).0;
    assert_ne!(gray, 0x0000FF);

    player.scene_set_theme(themed, "red").unwrap();
    assert_eq!(pixels(&mut player, &buffer), (0x0000FF, gray));
    assert_eq!(
        player.scene_set_theme(themed, "missing"),
        Err(Error::InvalidData)
    );
    player.scene_set_theme(themed, "").unwrap();
    assert_eq!(pixels(&mut player, &buffer), (gray, gray));
}

#[test]
fn players_with_linked_nodes_drop_cleanly() {
    for _ in 0..3 {
        let mut stage = Stage::new();
        let a = stage.rect(0.0, 0.0, 10.0, 10.0, RED);
        let clip = stage.rect(0.0, 0.0, 5.0, 5.0, WHITE);
        let mask = stage.scene().group().unwrap();
        let inside = stage.rect(0.0, 0.0, 5.0, 5.0, WHITE);
        let animation = stage
            .scene()
            .animation(&CString::new(FADING_BLUE).unwrap(), None)
            .unwrap();
        let group = stage.scene().group().unwrap();
        stage.scene().add(mask, inside).unwrap();
        stage.scene().add(group, a).unwrap();
        stage.scene().add(group, animation).unwrap();
        stage.scene().set_clip(a, Some(clip)).unwrap();
        stage
            .scene()
            .set_mask(group, Some((mask, MaskMode::Luma)))
            .unwrap();
        stage.show(group);
        let _ = stage.pixel(1.0, 1.0);
    }
}
