use std::ffi::CStr;
use std::ptr;

use super::draw_tests::*;
use super::{Script, ScriptError};
use crate::assets::Assets;
use crate::renderer::tvg::*;
use crate::scene::Scene;
use crate::{Layout, Rgba};

const PNG: &[u8] = include_bytes!("../../assets/images/red.png");
const FONT: &[u8] = include_bytes!("../../deps/thorvg/test/res/PublicSans-Regular.ttf");
const SQUARES: &[u8] = include_bytes!("../../assets/images/red_and_blue.png");
const LOTTIE: &[u8] = include_bytes!("../../assets/animations/lottie/walk.json");

pub(super) fn asset(name: &str) -> Option<Vec<u8>> {
    let name = name.trim_start_matches(['.', '/']);
    let bytes = match name {
        "red.png" => PNG,
        "squares" => SQUARES,
        "Public.ttf" => FONT,
        "walk" => LOTTIE,
        "empty" => b"",
        "broken" => b"\x89PNG and no more",
        "words" => b"neither of the two",
        _ => return super::slot_tests::asset(name),
    };
    Some(bytes.to_vec())
}

type Case = (&'static str, &'static [&'static str], unsafe fn(Tvg_Paint));

fn draws_the_same(cases: &[Case], first: &str) {
    for (what, frames, make) in cases {
        let frames: Vec<_> = std::iter::once(first)
            .chain(frames.iter().copied())
            .collect();
        let expected = direct_scene(*make);
        let (pixels, is_drawn) = scripted(&frames);
        assert!(is_drawn, "{what}: not drawn anew");
        let wrong = pixels.iter().zip(&expected).filter(|(a, b)| a != b).count();
        assert_eq!(wrong, 0, "{what}");
        let (pixels, _) = scripted(&[&frames.join("\n")]);
        let wrong = pixels.iter().zip(&expected).filter(|(a, b)| a != b).count();
        assert_eq!(wrong, 0, "{what}, at once");
        let (before, _) = scripted(&frames[..frames.len() - 1]);
        assert!(before != pixels, "{what}: as it was");
    }
}

unsafe fn text(font: &CStr, points: f32, says: &CStr, [r, g, b]: [u8; 3]) -> Tvg_Paint {
    let text = tvg_text_new();
    tvg_text_set_font(text, font.as_ptr());
    tvg_text_set_size(text, points);
    tvg_text_set_text(text, says.as_ptr());
    tvg_text_set_color(text, r, g, b);
    text
}

unsafe fn load_public() {
    let (data, len) = (FONT.as_ptr().cast(), FONT.len() as u32);
    tvg_font_load_data(c"public".as_ptr(), data, len, c"ttf".as_ptr(), true);
}

unsafe fn public(points: f32, says: &CStr, color: [u8; 3]) -> Tvg_Paint {
    load_public();
    text(c"public", points, says, color)
}

const TEXT: &str = "t = node.new 2
    r = root
    node.add r t
    text.set-text t 'Hey~you'";
const WORDS: &str = "t = node.new 2
    r = root
    node.add r t
    text.set-font t '' 20
    text.set-text t 'one~two~three~fourfivesix'";

unsafe fn words() -> Tvg_Paint {
    text(c"default", 15.0, c"one two three fourfivesix", [0; 3])
}

#[test]
fn a_text_is_that_of_thorvg() {
    draws_the_same(
        &[
            ("another text", &["text.set-text t 'gone'"], |root| unsafe {
                tvg_scene_add(root, text(c"default", 12.0, c"gone", [0; 3]));
            }),
            ("another size", &["text.set-font t '' 40"], |root| unsafe {
                tvg_scene_add(root, text(c"default", 30.0, c"Hey you", [0; 3]));
            }),
            (
                "a font of the script's",
                &["text.set-font t 'Public' 24"],
                |root| unsafe {
                    tvg_scene_add(root, public(18.0, c"Hey you", [0; 3]));
                },
            ),
            (
                "a font there is not",
                &["text.set-font t 'none' 24"],
                |root| unsafe {
                    tvg_scene_add(root, text(c"default", 18.0, c"Hey you", [0; 3]));
                },
            ),
            (
                "another colour",
                &["text.fill t 0xFF8000FF"],
                |root| unsafe {
                    tvg_scene_add(root, text(c"default", 12.0, c"Hey you", [255, 128, 0]));
                },
            ),
            (
                "an outline, of another width than before",
                &[
                    "text.set-font t '' 40\n text.set-outline t 6 0xFF0000FF",
                    "text.set-outline t 3 0x0000FFFF",
                ],
                |root| unsafe {
                    let text = text(c"default", 30.0, c"Hey you", [0; 3]);
                    tvg_text_set_outline(text, 3.0, 0, 0, 255);
                    tvg_scene_add(root, text);
                },
            ),
            (
                "an outline that stays as wide in another size",
                &["text.set-outline t 3 0x0000FFFF", "text.set-font t '' 40"],
                |root| unsafe {
                    let text = text(c"default", 30.0, c"Hey you", [0; 3]);
                    tvg_text_set_outline(text, 3.0, 0, 0, 255);
                    tvg_scene_add(root, text);
                },
            ),
            (
                "no outline any more",
                &[
                    "text.set-font t '' 40\n text.set-outline t 6 0xFF0000FF",
                    "text.set-outline t 0 0xFF0000FF",
                ],
                |root| unsafe {
                    tvg_scene_add(root, text(c"default", 30.0, c"Hey you", [0; 3]));
                },
            ),
            (
                "an outline one can see through",
                &[
                    "text.set-font t '' 40\n text.set-outline t 6 0xFF0000FF",
                    "text.set-outline t 6 0xFF000000",
                ],
                |root| unsafe {
                    tvg_scene_add(root, text(c"default", 30.0, c"Hey you", [0; 3]));
                },
            ),
            ("spacing", &["text.set-spacing t 1.5 1"], |root| unsafe {
                let text = text(c"default", 12.0, c"Hey you", [0; 3]);
                tvg_text_spacing(text, 1.5, 1.0);
                tvg_scene_add(root, text);
            }),
            (
                "at its middle",
                &["node.set-position t 50 50\n text.set-align t 0.5 0.5"],
                |root| unsafe {
                    let text = text(c"default", 12.0, c"Hey you", [0; 3]);
                    tvg_text_align(text, 0.5, 0.5);
                    tvg_scene_add(root, placed(text, [1.0, 0.0, 0.0, 1.0, 50.0, 50.0]));
                },
            ),
            (
                "a copy with its own",
                &["k = node.duplicate t
                text.set-text t 'gone'
                node.set-position k 0 40
                node.add r k"],
                |root| unsafe {
                    tvg_scene_add(root, text(c"default", 12.0, c"gone", [0; 3]));
                    let text = text(c"default", 12.0, c"Hey you", [0; 3]);
                    tvg_scene_add(root, placed(text, [1.0, 0.0, 0.0, 1.0, 0.0, 40.0]));
                },
            ),
            (
                "how a node goes with others",
                &[
                    "node.set-opacity t 0.5\n node.set-blend t 1",
                    "text.set-text t 'gone'",
                ],
                |root| unsafe {
                    let text = text(c"default", 12.0, c"gone", [0; 3]);
                    tvg_paint_set_opacity(text, 128);
                    tvg_paint_set_blend_method(text, Tvg_Blend_Method_TVG_BLEND_METHOD_MULTIPLY);
                    tvg_scene_add(root, text);
                },
            ),
            (
                "a clip and a mask",
                &["c = node.new 1
                rect c 0 0 30 99 0
                d = node.new 1
                rect d 10 0 99 99 0
                fill d 0xFF
                node.set-clip t 1 c
                node.set-mask t 1 d 0"],
                |root| unsafe {
                    let text = text(c"default", 12.0, c"Hey you", [0; 3]);
                    tvg_paint_set_clip(text, rect(0.0, 0.0, 30.0, 99.0, [0; 4]));
                    let mask = rect(10.0, 0.0, 99.0, 99.0, [0, 0, 0, 255]);
                    let alpha = Tvg_Mask_Method_TVG_MASK_METHOD_ALPHA;
                    tvg_paint_set_mask_method(text, mask, alpha);
                    tvg_scene_add(root, text);
                },
            ),
        ],
        TEXT,
    );
}

#[test]
fn a_text_can_be_in_a_font_of_the_app() {
    let expected = direct_scene(|root| unsafe {
        tvg_scene_add(root, public(18.0, c"Hey you", [0; 3]));
    });
    let mut player = player();
    unsafe { load_public() };
    let wasm = script(&[TEXT, "text.set-font t 'public' 24"]);
    player
        .load_script_data(&wasm, SIDE as f32, SIDE as f32)
        .unwrap();
    player.tick(10.0).unwrap();
    assert!(player.pixels() != expected);
    player.tick(10.0).unwrap();
    assert!(player.pixels() == expected);
}

#[test]
fn a_text_has_the_lines_of_thorvg() {
    draws_the_same(
        &[
            ("words", &["text.set-box t 60 0 2"], |root| unsafe {
                let text = words();
                tvg_text_layout(text, 60.0, 0.0);
                tvg_text_wrap_mode(text, Tvg_Text_Wrap_TVG_TEXT_WRAP_WORD);
                tvg_scene_add(root, text);
            }),
            (
                "characters",
                &["text.set-box t 60 0 2", "text.set-box t 70 0 1"],
                |root| unsafe {
                    let text = words();
                    tvg_text_layout(text, 70.0, 0.0);
                    tvg_text_wrap_mode(text, Tvg_Text_Wrap_TVG_TEXT_WRAP_CHARACTER);
                    tvg_scene_add(root, text);
                },
            ),
            (
                "words and characters, further apart and to the right",
                &["text.set-box t 60 100 3\n text.set-spacing t 1 1.5\n text.set-align t 1 1"],
                |root| unsafe {
                    let text = words();
                    tvg_text_layout(text, 60.0, 100.0);
                    tvg_text_spacing(text, 1.0, 1.5);
                    tvg_text_align(text, 1.0, 1.0);
                    tvg_text_wrap_mode(text, Tvg_Text_Wrap_TVG_TEXT_WRAP_SMART);
                    tvg_scene_add(root, text);
                },
            ),
            (
                "one that is cut",
                &["text.set-box t 60 0 4"],
                |root| unsafe {
                    let text = words();
                    tvg_text_layout(text, 60.0, 0.0);
                    tvg_text_wrap_mode(text, Tvg_Text_Wrap_TVG_TEXT_WRAP_ELLIPSIS);
                    tvg_scene_add(root, text);
                },
            ),
            (
                "one again",
                &["text.set-box t 60 0 2", "text.set-box t 0 0 0"],
                |root| unsafe {
                    tvg_scene_add(root, words());
                },
            ),
        ],
        WORDS,
    );
}

fn off(a: &[u32], b: &[u32]) -> u8 {
    let pairs = a
        .iter()
        .zip(b)
        .map(|(a, b)| (a.to_le_bytes(), b.to_le_bytes()));
    let channels = pairs.flat_map(|(a, b)| a.into_iter().zip(b));
    channels.map(|(a, b)| a.abs_diff(b)).max().unwrap()
}

#[test]
fn a_text_can_be_seen_through() {
    let own = format!("{TEXT}\n text.set-font t '' 44\n text.fill t 0xFF800080");
    let expected = direct_scene(|root| unsafe {
        let text = text(c"default", 33.0, c"Hey you", [255, 128, 0]);
        tvg_paint_set_opacity(text, 128);
        tvg_scene_add(root, text);
    });
    let (pixels, _) = scripted(&[&own]);
    assert!(off(&pixels, &expected) <= 2);
    let (pixels, _) = scripted(&[&own, "text.fill t 0xFF8000FF"]);
    let expected = direct_scene(|root| unsafe {
        tvg_scene_add(root, text(c"default", 33.0, c"Hey you", [255, 128, 0]));
    });
    assert!(pixels == expected);
}

unsafe fn picture(data: &[u8], of_type: &CStr) -> Tvg_Paint {
    let picture = tvg_picture_new();
    let (data, len) = (data.as_ptr().cast(), data.len() as u32);
    tvg_picture_load_data(picture, data, len, of_type.as_ptr(), ptr::null(), true);
    picture
}

unsafe fn stretched(picture: Tvg_Paint, x: f32, y: f32) -> Tvg_Paint {
    placed(picture, [x, 0.0, 0.0, y, 0.0, 0.0])
}

const PIXELS: [u32; 4] = [0xFF00_00FF, 0x8000_FF00, 0xFFFF_0000, 0];

unsafe fn pixels() -> Tvg_Paint {
    let picture = tvg_picture_new();
    let colors = Tvg_Colorspace_TVG_COLORSPACE_ABGR8888S;
    let pixels = Box::leak(Box::new(PIXELS)).as_ptr();
    tvg_picture_load_pixels(picture, pixels, 2, 2, 2, colors, true);
    picture
}

const PICTURE: &str = "rect n 0 0 50 50 0
    fill n 0x00FF00FF
    t = node.new 3
    r = root
    node.add r t";

unsafe fn green(root: Tvg_Paint) {
    tvg_scene_add(root, rect(0.0, 0.0, 50.0, 50.0, FULL_GREEN));
}

#[test]
fn a_picture_is_that_of_thorvg() {
    draws_the_same(
        &[
            (
                "a file",
                &["load = picture.load t 'red.png'"],
                |root| unsafe {
                    green(root);
                    tvg_scene_add(root, picture(PNG, c"png"));
                },
            ),
            (
                "a file in place of another",
                &[
                    "load = picture.load t 'red.png'",
                    "load = picture.load t 'squares'",
                ],
                |root| unsafe {
                    green(root);
                    tvg_scene_add(root, picture(SQUARES, c"png"));
                },
            ),
            (
                "one that stays for want of another",
                &[
                    "load = picture.load t 'squares'",
                    "load = picture.load t 'none'
                    load = picture.load t 'broken'
                    load = picture.load t 'words'
                    load = picture.load t 'empty'
                    load = picture.load t 'walk'
                    node.set-position t 9 9",
                ],
                |root| unsafe {
                    green(root);
                    let picture = picture(SQUARES, c"png");
                    tvg_scene_add(root, placed(picture, [1.0, 0.0, 0.0, 1.0, 9.0, 9.0]));
                },
            ),
            (
                "a size, that stays for another file",
                &[
                    "load = picture.load t 'red.png'\n picture.set-size t 80 30",
                    "load = picture.load t 'squares'",
                ],
                |root| unsafe {
                    green(root);
                    tvg_scene_add(root, stretched(picture(SQUARES, c"png"), 10.0, 7.5));
                },
            ),
            (
                "pixels",
                &[
                    "load = picture.load t 'red.png'",
                    "picture.set-size t 40 60",
                    "picture.set-pixels t 2 2 [255,0,0,255,0,255,0,128,0,0,255,255,0,0,0,0]",
                ],
                |root| unsafe {
                    green(root);
                    tvg_scene_add(root, stretched(pixels(), 20.0, 30.0));
                },
            ),
            (
                "pixels in place of others",
                &[
                    "picture.set-pixels t 1 1 [9,9,9,255]\n picture.set-size t 40 60",
                    "picture.set-pixels t 2 2 [1,2,3,255,4,5,6,255,7,8,9,255,0,0,0,9]",
                    "picture.set-pixels t 2 2 [255,0,0,255,0,255,0,128,0,0,255,255,0,0,0,0]",
                ],
                |root| unsafe {
                    green(root);
                    tvg_scene_add(root, stretched(pixels(), 20.0, 30.0));
                },
            ),
            (
                "how it goes with what is under it, before there is a picture",
                &[
                    "node.set-opacity t 0.5\n node.set-blend t 1",
                    "picture.set-size t 80 80\n load = picture.load t 'red.png'",
                ],
                |root| unsafe {
                    green(root);
                    let picture = stretched(picture(PNG, c"png"), 10.0, 10.0);
                    tvg_paint_set_opacity(picture, 128);
                    tvg_paint_set_blend_method(picture, 1);
                    tvg_scene_add(root, picture);
                },
            ),
            (
                "the same after",
                &[
                    "load = picture.load t 'squares'",
                    "node.set-opacity t 0.5\n node.set-blend t 2",
                ],
                |root| unsafe {
                    green(root);
                    let picture = picture(SQUARES, c"png");
                    tvg_paint_set_opacity(picture, 128);
                    tvg_paint_set_blend_method(picture, 2);
                    tvg_scene_add(root, picture);
                },
            ),
            (
                "a clip",
                &["load = picture.load t 'squares'\n c = node.new 1
                ellipse c 4 2 3 2\n node.set-clip t 1 c"],
                |root| unsafe {
                    green(root);
                    let picture = picture(SQUARES, c"png");
                    let clip = tvg_shape_new();
                    tvg_shape_append_circle(clip, 4.0, 2.0, 3.0, 2.0, true);
                    tvg_paint_set_clip(picture, clip);
                    tvg_scene_add(root, picture);
                },
            ),
            (
                "no mask any more",
                &[
                    "picture.set-size t 80 80\n load = picture.load t 'red.png'
                    c = node.new 1\n ellipse c 40 40 20 20\n fill c 0xFF\n node.set-mask t 1 c 0
                    node.set-blend t 2",
                    "node.set-mask t 0 0 0",
                ],
                |root| unsafe {
                    green(root);
                    let picture = stretched(picture(PNG, c"png"), 10.0, 10.0);
                    tvg_paint_set_blend_method(picture, 2);
                    tvg_scene_add(root, picture);
                },
            ),
            (
                "one that masks",
                &["load = picture.load t 'squares'\n node.set-mask n 1 t 0"],
                |root| unsafe {
                    let green = rect(0.0, 0.0, 50.0, 50.0, FULL_GREEN);
                    tvg_paint_set_mask_method(green, picture(SQUARES, c"png"), 1);
                    tvg_scene_add(root, green);
                },
            ),
            (
                "copies, of which one is another then",
                &[
                    "picture.set-pixels t 2 2 [255,0,0,255,0,255,0,128,0,0,255,255,0,0,0,0]
                    picture.set-size t 20 20
                    k = node.duplicate t
                    node.set-position k 60 0
                    node.add r k",
                    "picture.set-pixels t 1 1 [255,0,0,255]",
                ],
                |root| unsafe {
                    green(root);
                    tvg_scene_add(root, rect(0.0, 0.0, 20.0, 20.0, FULL_RED));
                    let copy = placed(pixels(), [10.0, 0.0, 0.0, 10.0, 60.0, 0.0]);
                    tvg_scene_add(root, copy);
                },
            ),
        ],
        PICTURE,
    );
}

#[test]
fn a_masked_picture_is_nearly_that_of_thorvg() {
    let expected = direct_scene(|root| unsafe {
        green(root);
        let picture = stretched(picture(PNG, c"png"), 10.0, 10.0);
        tvg_paint_set_opacity(picture, 128);
        let mask = circle(40.0, 40.0, 20.0, [0, 0, 0, 200]);
        tvg_paint_set_mask_method(picture, mask, 1);
        tvg_scene_add(root, picture);
    });
    let mask = "c = node.new 1
        ellipse c 40 40 20 20
        fill c 0xC8
        node.set-mask t 1 c 0
        node.set-opacity t 0.5";
    let loaded = "picture.set-size t 80 80\n load = picture.load t 'red.png'";
    for frames in [[PICTURE, mask, loaded], [PICTURE, loaded, mask]] {
        let off = off(&scripted(&frames).0, &expected);
        assert!(off <= 2, "{off}");
    }
}

unsafe fn walk(frame: f32) -> Tvg_Paint {
    let animation = tvg_animation_new();
    let picture = tvg_animation_get_picture(animation);
    let (data, len) = (LOTTIE.as_ptr().cast(), LOTTIE.len() as u32);
    let of_type = c"lottie+json".as_ptr();
    tvg_picture_load_data(picture, data, len, of_type, ptr::null(), true);
    tvg_animation_set_frame(animation, frame);
    picture
}

const ANIMATION: &str = "t = node.new 4
    r = root
    node.add r t
    animation.load t 'walk' 512";

fn waiting(first: &str, frames: usize) -> Vec<&str> {
    let mut all = vec![first];
    all.resize(1 + frames, "");
    all
}

#[test]
fn an_animation_is_that_of_thorvg() {
    draws_the_same(
        &[
            ("a frame", &["animation.set-frame t 4"], |root| unsafe {
                tvg_scene_add(root, walk(4.0));
            }),
            (
                "a frame between two, that is seen through",
                &["animation.set-frame t 4.5\n node.set-opacity t 0.5\n node.set-position t 5 9"],
                |root| unsafe {
                    let walk = placed(walk(4.5), [1.0, 0.0, 0.0, 1.0, 5.0, 9.0]);
                    tvg_paint_set_opacity(walk, 128);
                    tvg_scene_add(root, walk);
                },
            ),
            (
                "a copy that goes its own way",
                &[
                    "animation.set-frame t 2\n k = node.duplicate t
                    node.set-position k 0 50\n node.add r k",
                    "animation.set-frame t 6",
                ],
                |root| unsafe {
                    tvg_scene_add(root, walk(6.0));
                    tvg_scene_add(root, placed(walk(2.0), [1.0, 0.0, 0.0, 1.0, 0.0, 50.0]));
                },
            ),
            (
                "one that was hidden",
                &[
                    "node.set-visible t 0\n animation.set-frame t 3",
                    "node.set-visible t 1",
                ],
                |root| unsafe {
                    tvg_scene_add(root, walk(3.0));
                },
            ),
            (
                "one that was out of the scene",
                &["node.detach t\n animation.set-frame t 3", "node.add r t"],
                |root| unsafe {
                    tvg_scene_add(root, walk(3.0));
                },
            ),
            (
                "one that stays for want of another",
                &[
                    "animation.load t 'none' 512\n animation.load t 'red.png' 512
                animation.set-frame t 5",
                ],
                |root| unsafe {
                    tvg_scene_add(root, walk(5.0));
                },
            ),
            (
                "one that is loaded again, from its start",
                &[
                    "animation.set-frame t 5",
                    "animation.load t 'walk' 512\n node.set-position t 0 10",
                ],
                |root| unsafe {
                    tvg_scene_add(root, placed(walk(0.0), [1.0, 0.0, 0.0, 1.0, 0.0, 10.0]));
                },
            ),
        ],
        ANIMATION,
    );
}

#[test]
fn an_animation_that_loops_is_never_complete() {
    let _player = player();
    let mut scene = Scene::new(assets()).unwrap();
    let id = made(&mut scene, Scene::create_animation);
    scene.load_animation(id, b"walk").unwrap().unwrap();
    scene.play(id).unwrap();
    scene.go_on(5.0);
    assert_eq!(scene.is_complete(id), Ok(true));
    scene.set_looping(id, false).unwrap();
    assert_eq!(scene.is_complete(id), Ok(true));
    scene.set_looping(id, true).unwrap();
    assert_eq!(scene.is_complete(id), Ok(false));
    scene.go_on(0.1);
    assert_eq!(scene.frame(id), Ok(10.0));
    scene.play(id).unwrap();
    scene.go_on(5.0);
    assert_eq!(scene.is_complete(id), Ok(false));
}

#[test]
fn an_animation_goes_on_with_the_player() {
    for (what, set, frames, at) in [
        ("still", "", 3, 0.0),
        ("playing", "animation.play t", 3, 3.0),
        ("fast", "animation.set-speed t 2\n animation.play t", 3, 6.0),
        ("over", "animation.play t", 14, 10.0),
        (
            "around",
            "animation.set-looping t 1\n animation.play t",
            14,
            4.0,
        ),
        (
            "backwards",
            "animation.set-speed t -1\n animation.play t",
            3,
            7.0,
        ),
        (
            "backwards and around",
            "animation.set-speed t -1\n animation.set-looping t 1\n animation.play t",
            13,
            7.0,
        ),
        (
            "backwards and over",
            "animation.set-speed t -1\n animation.play t",
            14,
            0.0,
        ),
        (
            "in a part, around",
            "animation.set-segment t 2 6\n animation.set-looping t 1\n animation.play t",
            5,
            3.0,
        ),
        (
            "in a part, over",
            "animation.set-segment t 2 6\n animation.play t",
            9,
            6.0,
        ),
        (
            "in a part of nothing, around",
            "animation.set-segment t 4 4\n animation.set-looping t 1\n animation.play t",
            5,
            4.0,
        ),
        (
            "paused",
            "animation.play t\n animation.pause t\n animation.set-frame t 5",
            5,
            5.0,
        ),
    ] {
        let mut player = player();
        let first = format!("{ANIMATION}\n {set}");
        let wasm = script(&waiting(&first, frames));
        player
            .load_script_data(&wasm, SIDE as f32, SIDE as f32)
            .unwrap();
        player.tick(0.0).unwrap();
        for _ in 0..frames {
            player.tick(100.0).unwrap();
        }
        assert_eq!(player.script_error(), None, "{what}");
        let expected = [at - 0.001, at, at + 0.001].map(|at| {
            let _player = self::player();
            drawn(at)
        });
        let pixels = player.pixels();
        let least = expected.iter().map(|expected| off(pixels, expected)).min();
        assert!(least.unwrap() <= 3, "{what}: {least:?}");
    }
}

fn drawn(frame: f32) -> Vec<u32> {
    unsafe {
        let mut pixels = vec![0_u32; (SIDE * SIDE) as usize];
        let canvas = tvg_swcanvas_create(Tvg_Engine_Option_TVG_ENGINE_OPTION_DEFAULT);
        let abgr = Tvg_Colorspace_TVG_COLORSPACE_ABGR8888;
        tvg_swcanvas_set_target(canvas, pixels.as_mut_ptr(), SIDE, SIDE, SIDE, abgr);
        tvg_canvas_add(canvas, walk(frame.max(0.0)));
        tvg_canvas_update(canvas);
        tvg_canvas_draw(canvas, true);
        tvg_canvas_sync(canvas);
        tvg_canvas_destroy(canvas);
        pixels
    }
}

#[test]
fn a_wrong_call_to_another_kind_is_refused() {
    let first = format!(
        "{GROUP}\n {}",
        "t = node.new 2\n i = node.new 3\n a = node.new 4"
    );
    let long = format!("load = picture.load i '{}'", "n".repeat(1025));
    let long_font = format!("text.set-font t '{}' 9", "n".repeat(1025));
    for (call, why) in [
        ("text.set-text n 'no'", "not a text"),
        ("text.set-text t [255,254]", "not UTF-8"),
        ("text.set-font t [255,254] 9", "not UTF-8"),
        ("text.set-font t '' nan", "a hundred thousand"),
        ("text.set-font t '' 1.1e5", "a hundred thousand"),
        ("text.set-outline t nan 0", "a hundred thousand"),
        ("text.set-spacing t nan 1", "a hundred thousand"),
        ("text.set-align t 1 nan", "not finite"),
        ("text.set-box t nan 1 0", "a hundred thousand"),
        ("text.set-box t 1 1 5", "a choice"),
        ("text.fill g 0", "not a text"),
        (
            "text.set-font t '' 9e4\n text.set-text t 'far~too~large'",
            "a hundred thousand",
        ),
        ("load = picture.load t 'red.png'", "not a picture"),
        ("load = picture.load i [255]", "not UTF-8"),
        (&*long, "longer than"),
        (&*long_font, "longer than"),
        ("picture.set-pixels i 0 0 []", "pixels than"),
        ("picture.set-pixels i 1 1 [1,2,3]", "pixels than"),
        ("picture.set-pixels i 65536 65536 []", "pixels than"),
        (
            "picture.set-pixels i 2147483647 2147483647 [1,2,3,4]",
            "pixels than",
        ),
        ("picture.set-size i nan 1", "a hundred thousand"),
        ("animation.play i", "not an animation"),
        ("animation.load a [255] 512", "not UTF-8"),
        ("animation.set-frame a nan", "not finite"),
        ("animation.set-speed a inf", "not finite"),
        ("animation.set-segment a 0 nan", "not finite"),
        ("animation.set-segment a 6 2", "ends before it begins"),
        ("node.set-clip n 1 t", "not a shape"),
        ("node.add t n", "not a group"),
        ("node.add a n", "not a group"),
        ("rect i 0 0 1 1 0", "not a shape"),
        ("node.drop t\n text.fill t 0", "no more"),
        ("k = node.new 5", "a kind of node"),
    ] {
        let wasm = script(&[&first, call]);
        let _player = player();
        let assets = Assets::default();
        let mut script = Script::load(&wasm, [1.0, 1.0], assets).unwrap();
        script.update(0.0).unwrap();
        match script.update(0.0) {
            Err(ScriptError::Refused(is)) => assert!(is.contains(why), "{call}: {is}"),
            ran => panic!("{call}: {ran:?}"),
        }
    }
}

#[test]
fn what_is_asked_of_another_kind_is_answered() {
    let text = r#"(module
        (import "dotlottie:script/scene@0.1.0" "[constructor]node" (func $new (param i32) (result i32)))
        (import "dotlottie:script/scene@0.1.0" "[method]node.add" (func $add (param i32 i32)))
        (import "dotlottie:script/text@0.1.0" "set-text" (func $say (param i32 i32 i32)))
        (import "dotlottie:script/text@0.1.0" "set-box" (func $box (param i32 f32 f32 i32)))
        (import "dotlottie:script/text@0.1.0" "line-count" (func $lines (param i32) (result i32)))
        (import "dotlottie:script/text@0.1.0" "measure" (func $measure (param i32 i32)))
        (import "dotlottie:script/picture@0.1.0" "load" (func $load (param i32 i32 i32) (result i32)))
        (import "dotlottie:script/picture@0.1.0" "natural-size" (func $natural (param i32 i32)))
        (import "dotlottie:script/animation@0.1.0" "load" (func $read (param i32 i32 i32 i32)))
        (import "dotlottie:script/animation@0.1.0" "play" (func $play (param i32)))
        (import "dotlottie:script/animation@0.1.0" "frame" (func $frame (param i32) (result f32)))
        (import "dotlottie:script/animation@0.1.0" "is-complete" (func $over (param i32) (result i32)))
        (memory (export "memory") 1)
        (data (i32.const 1024) "squares")
        (data (i32.const 1040) "walk")
        (data (i32.const 1056) "none")
        (data (i32.const 1072) "one two")
        (global $t (mut i32) (i32.const 0))
        (global $i (mut i32) (i32.const 0))
        (global $a (mut i32) (i32.const 0))
        (global $nth (mut i32) (i32.const 0))
        (func $is (param i32) (if (i32.eqz (local.get 0)) (then unreachable)))
        (func $at (param $at i32) (param $is f32)
            (call $is (f32.eq (f32.load (local.get $at)) (local.get $is))))
        (func (export "dotlottie:script/lifecycle@0.1.0#init") (param f32 f32)
            (global.set $t (call $new (i32.const 2)))
            (global.set $i (call $new (i32.const 3)))
            (global.set $a (call $new (i32.const 4)))
            (call $add (i32.const 1) (global.get $a))
            (i64.store (i32.const 512) (i64.const -1))
            (i64.store (i32.const 520) (i64.const -1))
            (call $natural (global.get $i) (i32.const 512))
            (call $is (i32.eqz (i32.load8_u (i32.const 512))))
            (call $is (i32.eq (i32.load (i32.const 524)) (i32.const -1)))
            (call $is (i32.eqz (call $load (global.get $i) (i32.const 1056) (i32.const 4))))
            (call $is (i32.eq (i32.const 1) (call $load (global.get $i) (i32.const 1024) (i32.const 7))))
            (call $natural (global.get $i) (i32.const 512))
            (call $is (i32.eq (i32.const 1) (i32.load8_u (i32.const 512))))
            (call $at (i32.const 516) (f32.const 8))
            (call $at (i32.const 520) (f32.const 4))
            (call $is (i32.eq (i32.load (i32.const 524)) (i32.const -1)))
            (call $is (i32.eqz (call $load (global.get $i) (i32.const 1056) (i32.const 4))))
            (call $natural (global.get $i) (i32.const 512))
            (call $is (i32.eq (i32.const 1) (i32.load8_u (i32.const 512))))
            (call $at (i32.const 516) (f32.const 8))
            (call $read (global.get $a) (i32.const 1056) (i32.const 4) (i32.const 512))
            (call $is (i32.eqz (i32.load8_u (i32.const 512))))
            (call $read (global.get $a) (i32.const 1040) (i32.const 4) (i32.const 512))
            (call $is (i32.load8_u (i32.const 512)))
            (call $at (i32.const 516) (f32.const 10))
            (call $at (i32.const 520) (f32.const 1))
            (call $at (i32.const 524) (f32.const 100))
            (call $at (i32.const 528) (f32.const 50))
            (call $play (global.get $a))
            (call $is (f32.eq (call $frame (global.get $a)) (f32.const 0)))
            (call $say (global.get $t) (i32.const 1072) (i32.const 7))
            (call $is (i32.eq (i32.const 1) (call $lines (global.get $t))))
            (call $measure (global.get $t) (i32.const 512))
            (call $is (f32.gt (f32.load (i32.const 512)) (f32.const 40)))
            (call $is (f32.lt (f32.load (i32.const 512)) (f32.const 70)))
            (call $is (f32.gt (f32.load (i32.const 516)) (f32.const 12)))
            (call $is (f32.lt (f32.load (i32.const 516)) (f32.const 28)))
            (call $box (global.get $t) (f32.const 40) (f32.const 0) (i32.const 2))
            (call $is (i32.eq (i32.const 2) (call $lines (global.get $t))))
            (call $measure (global.get $t) (i32.const 520))
            (call $is (f32.lt (f32.load (i32.const 520)) (f32.load (i32.const 512))))
            (call $is (f32.gt (f32.load (i32.const 524)) (f32.load (i32.const 516)))))
        (func (export "dotlottie:script/lifecycle@0.1.0#update") (param f32)
            (global.set $nth (i32.add (global.get $nth) (i32.const 1)))
            (call $is (i32.eq (call $over (global.get $a)) (i32.ge_u (global.get $nth) (i32.const 10))))
            (call $is (f32.lt
                (f32.abs (f32.sub (call $frame (global.get $a)) (f32.convert_i32_u (global.get $nth))))
                (f32.const 0.001)))))"#;
    let mut player = player();
    let wasm = wat::parse_str(text).unwrap();
    player
        .load_script_data(&wasm, SIDE as f32, SIDE as f32)
        .unwrap();
    for frame in 0..10 {
        player.tick(100.0).unwrap();
        assert_eq!(player.script_error(), None, "{frame}");
    }
}

#[test]
fn what_is_long_is_drawn_too() {
    let text = r#"(module
        (import "dotlottie:script/scene@0.1.0" "[constructor]node" (func $new (param i32) (result i32)))
        (import "dotlottie:script/scene@0.1.0" "[method]node.add" (func $add (param i32 i32)))
        (import "dotlottie:script/text@0.1.0" "set-text" (func $say (param i32 i32 i32)))
        (import "dotlottie:script/text@0.1.0" "set-font" (func $font (param i32 i32 i32 f32)))
        (import "dotlottie:script/picture@0.1.0" "set-pixels" (func $pixels (param i32 i32 i32 i32 i32)))
        (memory (export "memory") 8)
        (func (export "dotlottie:script/lifecycle@0.1.0#init") (param f32 f32))
        (func (export "dotlottie:script/lifecycle@0.1.0#update") (param f32)
            (local $n i32)
            (memory.fill (i32.const 0) (i32.const 0xFF) (i32.const 360000))
            (local.set $n (call $new (i32.const 3)))
            (call $pixels (local.get $n) (i32.const 300) (i32.const 300) (i32.const 0) (i32.const 360000))
            (call $add (i32.const 1) (local.get $n))))"#;
    let mut player = player();
    let wasm = wat::parse_str(text).unwrap();
    player
        .load_script_data(&wasm, SIDE as f32, SIDE as f32)
        .unwrap();
    player.tick(10.0).unwrap();
    assert_eq!(player.script_error(), None);
    assert!(player.pixels().iter().all(|&pixel| pixel == u32::MAX));

    for (call, why) in [
        (
            "(call $say (local.get $n) (i32.const 0) (i32.const 300000))",
            "a text longer than 65,536 bytes",
        ),
        (
            "(call $font (local.get $n) (i32.const 0) (i32.const 300000) (f32.const 9))",
            "a name longer than 1,024 bytes",
        ),
    ] {
        let from = text.find("(local.set $n").unwrap();
        let to = text.len() - "))".len();
        let made = "(local.set $n (call $new (i32.const 2)))";
        let text = format!("{}{made}{call}{}", &text[..from], &text[to..]);
        let wasm = wat::parse_str(&text).unwrap();
        player
            .load_script_data(&wasm, SIDE as f32, SIDE as f32)
            .unwrap();
        player.tick(10.0).unwrap();
        let error = player.script_error();
        assert_eq!(error, Some(&ScriptError::Refused(why)), "{call}");
    }
}

#[test]
#[cfg(feature = "dotlottie")]
fn a_script_loads_what_is_in_the_container() {
    let images: &[u8] = include_bytes!("../../assets/animations/dotlottie/v2/set_random.lottie");
    let fonts: &[u8] = include_bytes!("../../assets/animations/dotlottie/v2/elapsed_time.lottie");
    let several: &[u8] =
        include_bytes!("../../assets/animations/dotlottie/v2/multi_anim_theme.lottie");
    let old: &[u8] = include_bytes!("../../assets/animations/dotlottie/v1/star_rating.lottie");
    let star = "animation.load t '251e9c3e-3cd5-4c75-b935-199dafd8ac4f' 512";
    let text = "t = node.new 2\n text.set-text t 'Hey'\n text.set-font t";
    for (what, container, call) in [
        (
            "a picture",
            images,
            "t = node.new 3\n picture.set-size t 90 90\n load = picture.load t 'image_0.png'",
        ),
        (
            "another",
            images,
            "t = node.new 3\n picture.set-size t 90 90\n load = picture.load t 'i/image_1.png'",
        ),
        (
            "an animation with pictures of its own",
            images,
            "t = node.new 4\n animation.load t 'random_timer' 512\n node.set-scale t 0.06 0.06",
        ),
        ("a font", fonts, &format!("{text} 'Bebas-Regular' 40")),
        (
            "an animation",
            several,
            "t = node.new 4\n animation.load t 'rect' 512\n node.set-scale t 0.1 0.1",
        ),
        (
            "one of an old container",
            old,
            &format!("t = node.new 4\n {star}\n node.set-scale t 0.05 0.05"),
        ),
    ] {
        let end = call.rfind('\'').unwrap();
        let other = format!("{}_none{}", &call[..end], &call[end..]);
        let [drawn, without] = [call, &other].map(|call| {
            let mut player = player();
            player.clear_asset_resolver();
            player.load_dotlottie_data(container).unwrap();
            let wasm = script(&[&format!("r = root\n {call}\n node.add r t")]);
            player
                .load_script_data(&wasm, SIDE as f32, SIDE as f32)
                .unwrap();
            player.tick(10.0).unwrap();
            assert_eq!(player.script_error(), None, "{what}");
            player.pixels().to_vec()
        });
        assert!(drawn != without, "{what}");
    }
}

fn made(scene: &mut Scene, make: fn(&mut Scene, u32) -> Result<(), &'static str>) -> u32 {
    let id = scene.reserve().unwrap();
    make(scene, id).unwrap();
    scene.add(1, id).unwrap();
    id
}

fn assets() -> Assets {
    Assets {
        user: Some(std::rc::Rc::new(asset)),
        ..Assets::default()
    }
}

fn drawn_in(pixels: &[u32]) -> [f32; 4] {
    let mut extent = [f32::INFINITY, f32::INFINITY, 0.0, 0.0];
    for (at, _) in pixels.iter().enumerate().filter(|(_, &pixel)| pixel != 0) {
        let [x, y] = [at as u32 % SIDE, at as u32 / SIDE].map(|at| at as f32);
        let [left, top, right, bottom] = extent;
        extent = [
            left.min(x),
            top.min(y),
            right.max(x + 1.0),
            bottom.max(y + 1.0),
        ];
    }
    extent
}

#[test]
fn what_is_no_shape_is_found_by_its_box() {
    let _player = player();
    let mut scene = Scene::new(assets()).unwrap();
    let picture = made(&mut scene, Scene::create_picture);
    let animation = made(&mut scene, Scene::create_animation);
    for id in [picture, animation] {
        assert_eq!(scene.bounds(id), Ok(None));
        assert_eq!(scene.contains(id, [0.0; 2]), Ok(false));
    }
    assert_eq!(scene.load_picture(picture, b"squares"), Ok(true));
    assert_eq!(scene.bounds(picture), Ok(Some([0.0, 0.0, 8.0, 4.0])));
    scene.set_size(picture, [40.0, 20.0]).unwrap();
    scene.set_position(picture, [30.0, 10.0]).unwrap();
    assert_eq!(scene.bounds(picture), Ok(Some([30.0, 10.0, 40.0, 20.0])));
    assert_eq!(scene.pick([69.0, 29.0]), Ok(Some(picture)));
    assert_eq!(scene.pick([71.0, 29.0]), Ok(None));
    scene
        .set_rotation(picture, std::f32::consts::FRAC_PI_2)
        .unwrap();
    let [x, y, w, h] = scene.bounds(picture).unwrap().unwrap();
    let near = |a: f32, b: f32| (a - b).abs() < 0.001;
    assert!(near(x, 10.0) && near(y, 10.0) && near(w, 20.0) && near(h, 40.0));
    assert_eq!(scene.contains(picture, [11.0, 49.0]), Ok(true));
    assert_eq!(scene.contains(picture, [31.0, 11.0]), Ok(false));

    assert!(scene.load_animation(animation, b"walk").unwrap().is_some());
    assert_eq!(scene.bounds(animation), Ok(Some([0.0, 0.0, 100.0, 50.0])));
    assert_eq!(scene.pick([15.0, 20.0]), Ok(Some(animation)));
    assert_eq!(scene.pick([15.0, 55.0]), Ok(None));
    scene.set_visible(animation, false).unwrap();
    assert_eq!(scene.pick([15.0, 20.0]), Ok(Some(picture)));
    let group = made(&mut scene, |scene, id| {
        scene.create(id, crate::scene::Kind::Group)
    });
    scene.add(group, picture).unwrap();
    assert_eq!(scene.contains(group, [11.0, 49.0]), Ok(true));
}

#[test]
fn a_text_is_where_it_is_drawn() {
    type Set = fn(&mut Scene, u32) -> Result<(), &'static str>;

    let mut player = player();
    let sets: [(&str, &str, Set); 9] = [
        ("as it is", "", |_, _| Ok(())),
        ("large", "text.set-font t '' 40", |scene, id| {
            scene.set_font(id, b"", 40.0)
        }),
        (
            "in another font, outlined",
            "text.set-font t 'Public' 30\n text.set-outline t 6 0xFF",
            |scene, id| {
                scene.set_font(id, b"Public", 30.0)?;
                scene.set_outline(id, 6.0, 0xFF)
            },
        ),
        (
            "in lines, to the right",
            "text.set-box t 40 60 2\n text.set-align t 1 1",
            |scene, id| {
                scene.set_box(id, [40.0, 60.0], 2)?;
                scene.set_align(id, [1.0; 2])
            },
        ),
        ("apart", "text.set-spacing t 1.6 1", |scene, id| {
            scene.set_spacing(id, [1.6, 1.0])
        }),
        ("of another scale", "node.set-scale t 1.5 2", |scene, id| {
            scene.set_scale(id, [1.5, 2.0])
        }),
        (
            "turned by a quarter",
            "node.set-rotation t 1.5707963267948966\n node.set-position t 60 9",
            |scene, id| {
                scene.set_rotation(id, std::f32::consts::FRAC_PI_2)?;
                scene.set_position(id, [60.0, 9.0])
            },
        ),
        ("of nothing", "text.set-text t ''", |scene, id| {
            scene.set_text(id, b"")
        }),
        ("of no size", "text.set-font t '' 0", |scene, id| {
            scene.set_font(id, b"", 0.0)
        }),
    ];
    for (what, calls, set) in sets {
        let calls = format!("{TEXT}\n node.set-position t 9 9\n {calls}");
        let wasm = script(&[&calls]);
        player
            .load_script_data(&wasm, SIDE as f32, SIDE as f32)
            .unwrap();
        player.tick(10.0).unwrap();
        assert_eq!(player.script_error(), None, "{what}");
        let drawn = drawn_in(player.pixels());

        let mut scene = Scene::new(assets()).unwrap();
        let text = made(&mut scene, Scene::create_text);
        scene.set_text(text, b"Hey you").unwrap();
        scene.set_position(text, [9.0, 9.0]).unwrap();
        scene.bounds(text).unwrap();
        scene.flush().unwrap();
        set(&mut scene, text).unwrap();
        let Some([x, y, w, h]) = scene.bounds(text).unwrap() else {
            assert_eq!(drawn[2], 0.0, "{what}");
            continue;
        };
        let bounds = [x, y, x + w, y + h];
        let within = bounds.map(|side| side.clamp(0.0, SIDE as f32));
        let is_near = within.iter().zip(drawn).all(|(a, b)| (a - b).abs() <= 1.5);
        assert!(is_near, "{what}: {bounds:?}, drawn {drawn:?}");
        let [middle_x, middle_y] = [x + w / 2.0, y + h / 2.0];
        assert_eq!(scene.pick([middle_x, middle_y]), Ok(Some(text)), "{what}");
        assert_eq!(scene.pick([x + w + 3.0, middle_y]), Ok(None), "{what}");
        let copy = scene.reserve().unwrap();
        scene.duplicate(text, copy).unwrap();
        assert_eq!(scene.bounds(copy), Ok(Some([x, y, w, h])), "{what}");
    }
}

#[test]
fn a_text_is_measured_up_to_what_goes_after_it() {
    type Set = fn(&mut Scene, u32) -> Result<(), &'static str>;

    let _player = player();
    let mut scene = Scene::new(assets()).unwrap();
    let sets: [(&str, Set); 5] = [
        ("as it is", |_, _| Ok(())),
        ("in another font", |scene, id| {
            scene.set_font(id, b"Public", 30.0)
        }),
        ("apart", |scene, id| scene.set_spacing(id, [1.5, 2.0])),
        ("small", |scene, id| scene.set_font(id, b"", 0.5)),
        ("at its end, in a box that breaks none", |scene, id| {
            scene.set_box(id, [0.0, 90.0], 2)?;
            scene.set_align(id, [1.0, 0.5])
        }),
    ];
    let is_near = |a: f32, b: f32, size: f32| (a - b).abs() <= size * 0.002;
    for (what, set) in sets {
        let [text, next] = [(); 2].map(|()| made(&mut scene, Scene::create_text));
        set(&mut scene, text).unwrap();
        set(&mut scene, next).unwrap();
        let mut wide = |of: &str| {
            scene.set_text(text, of.as_bytes()).unwrap();
            scene.measure(text).unwrap()[0]
        };
        let all = wide("hey you");
        for (before, after) in [("hey", " you"), ("hey ", "you"), ("", "hey you")] {
            let sum = wide(before) + wide(after);
            assert!(is_near(sum, all, all), "{what}: {before:?} {sum}, {all}");
        }
        let space = wide(" ");
        assert!(space > 0.0, "{what}");
        assert!(is_near(wide("   "), 3.0 * space, all), "{what}");
        assert!(is_near(wide("  hey  "), wide("hey") + 4.0 * space, all));
        let line = wide("i             ");
        assert!(line > wide("hey"), "{what}");
        assert_eq!(wide("hey\ni             \n"), line, "{what}");

        let right = |scene: &mut Scene, id| {
            let [x, _, w, _] = scene.bounds(id).unwrap().unwrap();
            x + w
        };
        scene.set_align(text, [0.0; 2]).unwrap();
        scene.set_align(next, [0.0; 2]).unwrap();
        scene.set_text(text, b"hey ").unwrap();
        scene.set_text(next, b"you").unwrap();
        let at = scene.measure(text).unwrap()[0];
        scene.set_position(next, [at, 0.0]).unwrap();
        let after = right(&mut scene, next);
        scene.set_text(text, b"hey you").unwrap();
        assert!(is_near(after, right(&mut scene, text), all), "{what}");
    }

    let text = made(&mut scene, Scene::create_text);
    assert_eq!(
        scene.measure(text),
        Ok([0.0, scene.measure(text).unwrap()[1]])
    );
    scene.set_text(text, b"hey you  ").unwrap();
    let whole = scene.measure(text).unwrap()[0];
    scene.set_box(text, [whole + 9.0, 0.0], 2).unwrap();
    let [_, _, ink, _] = scene.bounds(text).unwrap().unwrap();
    assert_eq!(scene.measure(text).unwrap()[0], ink);
    assert!(ink < whole);
    scene.set_font(text, b"", 0.0).unwrap();
    assert_eq!(scene.measure(text), Ok([0.0; 2]));
}

#[test]
#[cfg(feature = "dotlottie")]
fn a_script_draws_an_animation_as_the_player_does() {
    let container: &[u8] = include_bytes!("../../assets/animations/dotlottie/v2/set_random.lottie");
    let mut player = player();
    player.clear_asset_resolver();
    player.set_layout(Layout::default()).unwrap();
    player.load_dotlottie_data(container).unwrap();
    player
        .set_background(Rgba::new(255, 255, 255, 255))
        .unwrap();
    player.set_frame(500.0).unwrap();
    for frame in [0.0, 40.0, 100.0] {
        player.unload_script();
        player.set_frame(frame).unwrap();
        player.render().unwrap();
        let own = player.pixels().to_vec();

        player.set_frame(500.0).unwrap();
        let wasm = script(&[&format!(
            "r = root\n b = node.new 1\n rect b 0 0 512 512 0\n fill b 0xFFFFFFFF
            node.add r b\n t = node.new 4\n animation.load t 'random_timer' 512
            animation.set-frame t {frame}\n node.add r t"
        )]);
        player.load_script_data(&wasm, 512.0, 512.0).unwrap();
        player.tick(0.0).unwrap();
        assert_eq!(player.script_error(), None);
        let most = own.iter().zip(player.pixels()).map(|(a, b)| {
            let [a, b] = [a, b].map(|pixel| pixel.to_le_bytes());
            a.iter().zip(b).map(|(a, b)| a.abs_diff(b)).max().unwrap()
        });
        assert!(most.max().unwrap() <= 1, "frame {frame}");
        assert!(own.iter().any(|&pixel| pixel != own[0]), "frame {frame}");
    }
}

#[test]
fn there_are_only_so_many_texts() {
    let made = |count: u32| {
        let text = format!(
            r#"(module
            (import "dotlottie:script/scene@0.1.0" "[constructor]node" (func $new (param i32) (result i32)))
            (import "dotlottie:script/scene@0.1.0" "[method]node.add" (func $add (param i32 i32)))
            (import "dotlottie:script/text@0.1.0" "set-text" (func $say (param i32 i32 i32)))
            (memory (export "memory") 1)
            (data (i32.const 0) "a")
            (func (export "dotlottie:script/lifecycle@0.1.0#init") (param f32 f32)
                (local $nth i32) (local $n i32)
                (loop $l
                    (local.set $n (call $new (i32.const 2)))
                    (call $say (local.get $n) (i32.const 0) (i32.const 1))
                    (call $add (i32.const 1) (local.get $n))
                    (br_if $l (i32.lt_u
                        (local.tee $nth (i32.add (local.get $nth) (i32.const 1)))
                        (i32.const {count})))))
            (func (export "dotlottie:script/lifecycle@0.1.0#update") (param f32)))"#
        );
        wat::parse_str(text).unwrap()
    };
    let mut player = player();
    let side = SIDE as f32;
    player.load_script_data(&made(1 << 14), side, side).unwrap();
    player.tick(10.0).unwrap();
    assert_eq!(player.script_error(), None);
    player.unload_script();
    assert_eq!(
        player.load_script_data(&made((1 << 14) + 1), side, side),
        Err(ScriptError::Refused("more texts than a script may have"))
    );
}
