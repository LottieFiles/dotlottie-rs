use dotlottie_rs::scene::{
    Affine, BlendMode, ColorStop, Error, Gradient, MaskMode, NodeId, NodeKind, Scene, Spread,
    TextWrap,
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
    assert_eq!(stage.scene().len(), 5);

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

#[test]
fn the_main_animation_is_a_node() {
    let mut stage = Stage::new();
    let load = |stage: &mut Stage, json: &str| {
        stage
            .player
            .load_animation_data(&CString::new(json).unwrap())
            .unwrap();
    };
    load(&mut stage, SLOTTED_BLUE);
    let main = stage.scene().main();
    assert_eq!(stage.scene().kind(main), Ok(NodeKind::Animation));
    assert_eq!(stage.pixel(75.0, 75.0), BLUE_PX);

    stage
        .scene()
        .set_transform(main, Affine::scale(0.5, 0.5))
        .unwrap();
    assert_eq!(stage.pixel(25.0, 25.0), BLUE_PX);
    assert_eq!(stage.pixel(75.0, 75.0), CLEAR);

    stage.scene().set_visible(main, false).unwrap();
    assert_eq!(stage.pixel(25.0, 25.0), CLEAR);
    stage.scene().set_visible(main, true).unwrap();

    // Other nodes go above it, or below.
    let rect = stage.rect(0.0, 0.0, 100.0, 100.0, RED);
    stage.show(rect);
    assert_eq!(stage.pixel(25.0, 25.0), RED_PX);
    stage.scene().insert_below(rect, main).unwrap();
    assert_eq!(stage.pixel(25.0, 25.0), BLUE_PX);
    assert_eq!(stage.pixel(75.0, 75.0), RED_PX);

    let mask = stage.rect(0.0, 0.0, 10.0, 10.0, WHITE);
    stage
        .scene()
        .set_mask(main, Some((mask, MaskMode::Alpha)))
        .unwrap();
    assert_eq!(stage.pixel(5.0, 5.0), BLUE_PX);
    assert_eq!(stage.pixel(25.0, 25.0), RED_PX);

    // Another animation takes the same place and look.
    load(&mut stage, FADING_BLUE);
    assert_eq!(stage.scene().main(), main);
    assert_eq!(stage.pixel(5.0, 5.0), BLUE_PX);
    assert_eq!(stage.pixel(25.0, 25.0), RED_PX);
    stage.scene().set_mask(main, None).unwrap();
    stage.player.set_frame(29.0).unwrap();
    assert_eq!(stage.pixel(25.0, 25.0), RED_PX, "the player drives it");

    let scene = stage.scene();
    assert_eq!(scene.play(main), Err(Error::MainAnimation));
    assert_eq!(scene.total_frames(main), Err(Error::MainAnimation));
    assert_eq!(scene.reset_slots(main), Err(Error::MainAnimation));
    assert_eq!(scene.destroy(main), Err(Error::InvalidArgument));
    assert_eq!(scene.add(main, rect), Err(Error::WrongKind));

    stage.player.set_frame(0.0).unwrap();
    stage.scene().clear();
    assert_eq!(stage.scene().len(), 2);
    assert_eq!(stage.scene().main(), main);
    assert_eq!(stage.pixel(75.0, 75.0), BLUE_PX);
}

#[test]
fn the_main_animation_can_leave_the_tree() {
    let mut stage = Stage::new();
    stage
        .player
        .load_animation_data(&CString::new(SLOTTED_BLUE).unwrap())
        .unwrap();
    let (root, main) = (stage.scene().root(), stage.scene().main());

    stage.scene().detach(main).unwrap();
    assert_eq!(stage.pixel(50.0, 50.0), CLEAR);

    let group = stage.scene().group().unwrap();
    stage
        .scene()
        .set_transform(group, Affine::translation(50.0, 0.0))
        .unwrap();
    stage.scene().add(group, main).unwrap();
    stage.show(group);
    assert_eq!(stage.pixel(25.0, 50.0), CLEAR);
    assert_eq!(stage.pixel(75.0, 50.0), BLUE_PX);

    // As the mask of another node, it is not drawn itself.
    stage.scene().detach(main).unwrap();
    stage
        .scene()
        .set_transform(main, Affine::scale(0.5, 0.5))
        .unwrap();
    let rect = stage.rect(0.0, 0.0, 100.0, 100.0, RED);
    stage.show(rect);
    stage
        .scene()
        .set_mask(rect, Some((main, MaskMode::Alpha)))
        .unwrap();
    assert_eq!(stage.pixel(25.0, 25.0), RED_PX);
    assert_eq!(stage.pixel(75.0, 75.0), CLEAR);
    assert_eq!(stage.scene().add(root, main), Err(Error::InUse));

    stage
        .player
        .load_animation_data(&CString::new(FADING_BLUE).unwrap())
        .unwrap();
    assert_eq!(stage.pixel(25.0, 25.0), RED_PX);

    // Destroying the node it masks frees it, and a player drops cleanly either way.
    let other = Stage::new();
    stage.scene().destroy(rect).unwrap();
    stage.scene().add(root, main).unwrap();
    stage.scene().set_transform(main, Affine::IDENTITY).unwrap();
    assert_eq!(stage.pixel(75.0, 75.0), BLUE_PX);
    drop(other);

    let mut masked = Stage::new();
    let main = masked.scene().main();
    let rect = masked.rect(0.0, 0.0, 10.0, 10.0, RED);
    masked.show(rect);
    masked.scene().detach(main).unwrap();
    masked
        .scene()
        .set_mask(rect, Some((main, MaskMode::Alpha)))
        .unwrap();
    let _ = masked.pixel(1.0, 1.0);
}

#[test]
fn a_whole_path_is_appended_at_once() {
    let mut stage = Stage::new();
    let scene = stage.scene();
    let shape = scene.shape().unwrap();
    // A triangle, then a square with cubic sides.
    scene
        .append_path(shape, &[1, 2, 2, 0], &[10.0, 10.0, 90.0, 10.0, 50.0, 90.0])
        .unwrap();
    scene.set_fill(shape, RED).unwrap();
    stage.show(shape);
    assert_eq!(stage.pixel(50.0, 30.0), RED_PX);
    assert_eq!(stage.pixel(12.0, 80.0), CLEAR);

    let scene = stage.scene();
    assert_eq!(
        scene.append_path(shape, &[1, 2], &[0.0, 0.0]),
        Err(Error::InvalidArgument),
        "points must match the commands"
    );
    assert_eq!(
        scene.append_path(shape, &[7], &[]),
        Err(Error::InvalidArgument)
    );
    assert_eq!(scene.append_path(shape, &[], &[]), Ok(()));
    let long = vec![2u8; 70_000];
    let points = vec![0.0f32; 140_000];
    assert_eq!(
        scene.append_path(shape, &long, &points),
        Err(Error::LimitReached)
    );
}

#[test]
fn nodes_are_measured_and_hit_in_scene_units() {
    let mut stage = Stage::new();
    let low = stage.rect(10.0, 10.0, 40.0, 40.0, RED);
    let high = stage.rect(0.0, 0.0, 20.0, 20.0, GREEN);
    let scene = stage.scene();
    let group = scene.group().unwrap();
    let root = scene.root();
    scene.add(root, low).unwrap();
    scene.add(root, group).unwrap();
    scene.add(group, high).unwrap();
    scene
        .set_transform(group, Affine::translation(30.0, 30.0))
        .unwrap();

    assert_eq!(scene.bounds(low).unwrap(), Some([10.0, 10.0, 40.0, 40.0]));
    assert_eq!(scene.bounds(high).unwrap(), Some([30.0, 30.0, 20.0, 20.0]));
    assert_eq!(scene.bounds(group).unwrap(), Some([30.0, 30.0, 20.0, 20.0]));
    let empty = scene.shape().unwrap();
    assert_eq!(scene.bounds(empty).unwrap(), None);

    assert_eq!(scene.hit(15.0, 15.0), Some(low));
    assert_eq!(scene.hit(40.0, 40.0), Some(high), "the topmost node wins");
    let main = scene.main();
    assert_eq!(
        scene.hit(80.0, 80.0),
        Some(main),
        "the animation fills the stage"
    );
    assert_eq!(scene.hit(150.0, 80.0), None);
    assert_eq!(scene.parent(high).unwrap(), Some(group));
    assert_eq!(scene.parent(group).unwrap(), Some(root));
    assert_eq!(scene.parent(root).unwrap(), None);

    scene.set_visible(group, false).unwrap();
    assert_eq!(
        scene.hit(40.0, 40.0),
        Some(low),
        "hidden nodes are passed over"
    );
    scene.set_visible(group, true).unwrap();

    // A node's box turns with it: a square turned 45 degrees about its center.
    let turned = Affine::translation(-10.0, -10.0)
        .then(Affine::rotation(45.0))
        .then(Affine::translation(70.0, 70.0));
    scene.set_transform(group, turned).unwrap();
    assert!(scene.contains(high, 70.0, 70.0).unwrap());
    assert!(
        scene.contains(high, 70.0, 58.0).unwrap(),
        "inside the turned corner"
    );
    assert!(
        !scene.contains(high, 61.0, 61.0).unwrap(),
        "inside the upright box only"
    );
    assert_eq!(
        scene.contains(NodeId::from_bits(999), 0.0, 0.0),
        Err(Error::InvalidNode)
    );
}

#[test]
fn text_is_drawn_and_measured() {
    let mut stage = Stage::new();
    let scene = stage.scene();
    let text = scene.text().unwrap();
    assert_eq!(scene.kind(text).unwrap(), NodeKind::Text);
    assert_eq!(scene.bounds(text).unwrap(), None, "no text yet");

    scene.set_text(text, "HHHH").unwrap();
    scene.set_font_size(text, 40.0).unwrap();
    scene.set_fill(text, RED).unwrap();
    scene
        .set_transform(text, Affine::translation(10.0, 20.0))
        .unwrap();
    stage.show(text);

    let [x, y, width, height] = stage.scene().bounds(text).unwrap().expect("text has a box");
    assert!(
        (9.0..16.0).contains(&x) && (18.0..34.0).contains(&y),
        "{x} {y}"
    );
    assert!(width > 40.0 && height > 15.0, "{width} {height}");
    let mut red = 0;
    for step in 0..40 {
        let px = x + width * (step as f32 + 0.5) / 40.0;
        if stage.pixel(px, y + height / 2.0) == RED_PX {
            red += 1;
        }
    }
    assert!(red > 5, "the glyphs are filled: {red}");

    // Centering moves the text left of its origin by half its width.
    let scene = stage.scene();
    scene.set_text_align(text, 0.5, 0.0).unwrap();
    let centered = scene.bounds(text).unwrap().unwrap();
    assert!(
        (centered[0] - (x - width / 2.0)).abs() < 5.0,
        "{centered:?}"
    );

    // A narrow box wraps the words onto more lines.
    scene.set_text_align(text, 0.0, 0.0).unwrap();
    scene.set_text(text, "HH HH HH HH").unwrap();
    let one_line = scene.bounds(text).unwrap().unwrap();
    scene.set_text_box(text, 70.0, 0.0, TextWrap::Word).unwrap();
    let wrapped = scene.bounds(text).unwrap().unwrap();
    assert!(wrapped[3] > one_line[3] * 1.5, "{one_line:?} {wrapped:?}");
    assert!(wrapped[2] < one_line[2]);

    assert_eq!(
        scene.set_font(text, Some("no such font")),
        Err(Error::InvalidData)
    );
    assert_eq!(scene.set_font(text, None), Ok(()));
    assert_eq!(scene.set_font_size(text, 0.0), Err(Error::InvalidArgument));
    assert_eq!(scene.set_text(text, "a\0b"), Err(Error::InvalidArgument));
    let shape = scene.shape().unwrap();
    assert_eq!(scene.set_text(shape, "x"), Err(Error::WrongKind));
    assert_eq!(
        scene.append_rect(text, 0.0, 0.0, 1.0, 1.0, 0.0),
        Err(Error::WrongKind)
    );
    scene.destroy(text).unwrap();
    assert_eq!(scene.set_text(text, "x"), Err(Error::InvalidNode));
}

#[test]
fn images_of_a_dotlottie_become_nodes() {
    let mut player = Player::new();
    let mut buffer = vec![0u32; (SIZE * SIZE) as usize];
    player
        .set_sw_target(&mut buffer, SIZE, SIZE, SIZE, ColorSpace::ABGR8888)
        .unwrap();
    player
        .load_dotlottie_data(include_bytes!(
            "../assets/animations/dotlottie/v2/image.lottie"
        ))
        .unwrap();

    let image = player.scene_image("image_0.png").unwrap();
    assert_eq!(player.scene_image("missing.png"), Err(Error::InvalidData));
    let scene = player.scene_mut().unwrap();
    assert_eq!(scene.kind(image).unwrap(), NodeKind::Image);
    let (width, height) = scene.image_size(image).unwrap();
    assert!(width > 0.0 && height > 0.0);

    let root = scene.root();
    let main = scene.main();
    scene.set_visible(main, false).unwrap();
    scene.add(root, image).unwrap();
    // The stage of this file is 1080 units wide.
    scene.set_image_size(image, 500.0, 400.0).unwrap();
    scene
        .set_transform(image, Affine::translation(50.0, 50.0))
        .unwrap();
    let bounds = scene.bounds(image).unwrap().unwrap();
    for (got, want) in bounds.iter().zip([50.0, 50.0, 500.0, 400.0]) {
        assert!((got - want).abs() < 0.01, "{bounds:?}");
    }
    assert_eq!(scene.hit(300.0, 300.0), Some(image));
    assert_eq!(scene.image(b"not an image"), Err(Error::InvalidData));
    assert_eq!(
        scene.set_image_size(image, 0.0, 1.0),
        Err(Error::InvalidArgument)
    );

    player.render().unwrap();
    let drawn = buffer.iter().filter(|&&pixel| pixel >> 24 != 0).count();
    assert!(drawn > 2000, "the image is drawn: {drawn}");
}

#[test]
fn a_whole_tree_is_destroyed_at_once() {
    let mut stage = Stage::new();
    let leaf = stage.rect(0.0, 0.0, 10.0, 10.0, RED);
    let clip = stage.rect(0.0, 0.0, 5.0, 5.0, RED);
    let other = stage.rect(50.0, 50.0, 10.0, 10.0, GREEN);
    let scene = stage.scene();
    let (outer, inner) = (scene.group().unwrap(), scene.group().unwrap());
    let (root, main) = (scene.root(), scene.main());
    scene.add(root, outer).unwrap();
    scene.add(outer, inner).unwrap();
    scene.add(inner, leaf).unwrap();
    scene.set_clip(inner, Some(clip)).unwrap();
    scene.add(outer, main).unwrap();
    scene.add(root, other).unwrap();
    assert_eq!(scene.len(), 7);

    scene.destroy_tree(outer).unwrap();
    assert_eq!(
        scene.len(),
        3,
        "the root, the main animation and the other shape"
    );
    for gone in [outer, inner, leaf, clip] {
        assert_eq!(scene.kind(gone), Err(Error::InvalidNode));
    }
    assert_eq!(
        scene.parent(main).unwrap(),
        None,
        "the main animation is let go"
    );
    assert_eq!(scene.destroy_tree(root), Err(Error::InvalidArgument));
    assert_eq!(stage.pixel(55.0, 55.0), GREEN_PX);
    assert_eq!(stage.pixel(5.0, 5.0), CLEAR);
}

#[test]
fn a_node_scaled_to_nothing_comes_back() {
    let mut stage = Stage::new();
    let scene = stage.scene();
    let (group, shape) = (scene.group().unwrap(), scene.shape().unwrap());
    scene.append_rect(shape, 0.0, 0.0, 40.0, 40.0, 0.0).unwrap();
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
    scene
        .set_fill_gradient(
            shape,
            &Gradient::Linear {
                start: [0.0, 0.0],
                end: [40.0, 0.0],
                stops: &stops,
                spread: Spread::Pad,
            },
        )
        .unwrap();
    let root = scene.root();
    // Collapsed before it is ever in the tree, as an entrance animation does.
    scene.set_transform(group, Affine::scale(0.0, 0.0)).unwrap();
    scene.add(group, shape).unwrap();
    scene.add(root, group).unwrap();
    assert_eq!(stage.pixel(20.0, 20.0), CLEAR);
    stage
        .scene()
        .set_transform(group, Affine::IDENTITY)
        .unwrap();
    let (red, _, blue, alpha) = stage.pixel(20.0, 20.0);
    assert!(
        red > 100 && blue > 100 && alpha == 255,
        "{red} {blue} {alpha}"
    );
}

#[test]
fn animation_nodes_report_loops_and_completion() {
    use dotlottie_rs::scene::PlaybackEvent;
    let mut stage = Stage::new();
    let data = CString::new(FADING_BLUE).unwrap();
    let (looping, once) = {
        let scene = stage.scene();
        let looping = scene.animation(&data, None).unwrap();
        let once = scene.animation(&data, None).unwrap();
        scene.set_loop(looping, true).unwrap();
        scene.play(looping).unwrap();
        scene.play(once).unwrap();
        (looping, once)
    };
    assert_eq!(stage.scene().poll_event(), None);

    // The animation lasts a second.
    for _ in 0..25 {
        let _ = stage.player.tick(100.0);
    }
    let events: Vec<_> = std::iter::from_fn(|| stage.scene().poll_event()).collect();
    assert_eq!(
        events,
        [
            (looping, PlaybackEvent::Loop(1)),
            (once, PlaybackEvent::Complete),
            (looping, PlaybackEvent::Loop(2)),
        ]
    );
}

// A script plays the main animation through the player's clock and every
// other animation through the scene's, and the two keep the same time. They
// part in one place: after the last of a counted number of loops the player
// rewinds, where a node rests on its end.
#[test]
fn a_node_keeps_the_time_of_the_main_animation() {
    let modes = [
        Mode::Forward,
        Mode::Reverse,
        Mode::Bounce,
        Mode::ReverseBounce,
    ];
    let part = Segment {
        start: 5.0,
        end: 20.0,
    };
    let mut differences = Vec::new();
    for mode in modes {
        for (looping, count) in [(false, 0), (true, 0), (true, 2)] {
            for speed in [1.0, 2.5] {
                for segment in [None, Some(part)] {
                    let mut player = Player::new();
                    let mut buffer = vec![0u32; (SIZE * SIZE) as usize];
                    player
                        .set_sw_target(&mut buffer, SIZE, SIZE, SIZE, ColorSpace::ABGR8888)
                        .unwrap();
                    let data = CString::new(FADING_BLUE).unwrap();
                    player.load_animation_data(&data).unwrap();
                    player.set_mode(mode);
                    player.set_loop(looping);
                    player.set_loop_count(count);
                    player.set_speed(speed);
                    player.set_segment(segment).unwrap();

                    let scene = player.scene_mut().unwrap();
                    let node = scene.animation(&data, None).unwrap();
                    scene.set_mode(node, mode).unwrap();
                    scene.set_loop(node, looping).unwrap();
                    scene.set_loop_count(node, count).unwrap();
                    scene.set_speed(node, speed).unwrap();
                    scene.set_segment(node, segment).unwrap();
                    scene.play(node).unwrap();
                    player.play().unwrap();

                    for tick in 0..120 {
                        let _ = player.tick(37.0);
                        let scene = player.scene().unwrap();
                        if scene.is_complete(node).unwrap() {
                            break;
                        }
                        let main = (player.current_frame(), player.current_loop_count());
                        let other = (scene.frame(node).unwrap(), scene.loops(node).unwrap());
                        if (main.0 - other.0).abs() > 0.01 || main.1 != other.1 {
                            differences.push(format!(
                                "{mode:?} loop {looping} x{count} speed {speed} {segment:?}, \
                                 tick {tick}: main {main:?}, node {other:?}"
                            ));
                            break;
                        }
                    }
                }
            }
        }
    }
    assert!(differences.is_empty(), "{differences:#?}");
}
