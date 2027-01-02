use std::cell::RefCell;
use std::rc::Rc;

use super::held::MAX_HELD;
use super::{tvg, Along, Refused, Scene};
use crate::assets::Assets;
use crate::{ColorSpace, Player};

const SIDE: u32 = 512;
const DECODED: usize = 4 * (SIDE * SIDE) as usize;
const LOTTIE: &[u8] = include_bytes!("../../../assets/animations/lottie/walk.json");
const FONT: &[u8] = include_bytes!("../../../deps/thorvg/test/res/PublicSans-Regular.ttf");

type Asked = Rc<RefCell<Vec<String>>>;

fn chunk(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let checked = [kind, body].concat();
    let crc = checked.iter().fold(u32::MAX, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |crc, _| {
            crc >> 1 ^ if crc & 1 == 0 { 0 } else { 0xEDB8_8320 }
        })
    });
    let len = (body.len() as u32).to_be_bytes();

    [&len[..], &checked, &(!crc).to_be_bytes()].concat()
}

fn png([w, h]: [u32; 2], rows: &[u8]) -> Vec<u8> {
    let head = [&w.to_be_bytes()[..], &h.to_be_bytes(), &[1, 0, 0, 0, 0]].concat();
    let mut packed = vec![0x78, 0x01];
    let mut parts = rows.chunks(0xFFFF).peekable();
    while let Some(part) = parts.next() {
        let len = part.len() as u16;
        packed.push(u8::from(parts.peek().is_none()));
        packed.extend([len.to_le_bytes(), (!len).to_le_bytes()].concat());
        packed.extend(part);
    }
    let [a, b] = rows.iter().fold([1_u32, 0], |[a, b], byte| {
        let a = (a + u32::from(*byte)) % 65521;
        [a, (b + a) % 65521]
    });
    packed.extend((b << 16 | a).to_be_bytes());

    [
        b"\x89PNG\r\n\x1A\n".to_vec(),
        chunk(b"IHDR", &head),
        chunk(b"IDAT", &packed),
        chunk(b"IEND", b""),
    ]
    .concat()
}

fn stripes(nth: u32) -> Vec<u8> {
    let row = (0..SIDE / 8).map(|at| {
        if (at / nth).is_multiple_of(2) {
            0xFF
        } else {
            0
        }
    });
    let row: Vec<u8> = std::iter::once(0).chain(row).collect();

    png([SIDE; 2], &row.repeat(SIDE as usize))
}

fn base64(bytes: &[u8]) -> String {
    const ALL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let of_three = |three: &[u8]| {
        let bits = (0..3).fold(0, |bits, at| {
            bits << 8 | u32::from(*three.get(at).unwrap_or(&0))
        });
        [18, 12, 6, 0].map(|by| char::from(ALL[(bits >> by) as usize & 63]))
    };

    bytes.chunks(3).flat_map(of_three).collect()
}

fn lottie(image: &str) -> String {
    format!(
        r#"{{"v":"5.7.0","fr":10,"ip":0,"op":10,"w":64,"h":64,
        "assets":[{{"id":"i","w":64,"h":64,{image}}},{{"id":"s","u":"","p":"sound.mp3","e":0}}],
        "layers":[{{"ty":2,"ind":1,"ip":0,"op":10,"st":0,"refId":"i","ks":{{}}}}]}}"#
    )
}

fn asset(name: &str) -> Option<Vec<u8>> {
    let name = name.trim_start_matches("./");
    if let Some(nth) = name.strip_prefix("stripes ") {
        return Some(stripes(nth.parse().unwrap()));
    }
    Some(match name {
        "bomb" => png([30_000; 2], &[0; 64]),
        "none" => png([0, 8], &[0; 64]),
        "walk" => LOTTIE.to_vec(),
        "inside" => {
            let image = base64(&stripes(1));
            lottie(&format!(r#""e":1,"p":"data:image\/png;base64,{image}""#)).into_bytes()
        }
        "beside" => lottie(r#""e":0,"u":"stripes ","p":"1""#).into_bytes(),
        "open" => lottie(r#""e":0,"u":"","p":"stripes 1","sid":"image""#).into_bytes(),
        "Public.ttf" => FONT.to_vec(),
        _ => return None,
    })
}

fn player() -> Player {
    let mut player = Player::new();
    player.set_sw_target(8, 8, ColorSpace::ABGR8888).unwrap();
    player
}

fn scene() -> (Scene, Asked) {
    let asked = Asked::default();
    let assets = Assets {
        user: Some(Rc::new({
            let asked = asked.clone();
            move |name: &str| {
                asked.borrow_mut().push(name.to_owned());
                asset(name)
            }
        })),
        ..Assets::default()
    };

    (Scene::new(assets).unwrap(), asked)
}

type Make = fn(&mut Scene, u32) -> Result<(), Refused>;
type Fill<'a> = &'a dyn Fn(&mut Scene, u32) -> Result<(), Refused>;

fn made(scene: &mut Scene, make: Make) -> u32 {
    let id = scene.reserve().unwrap();
    make(scene, id).unwrap();
    scene.add(1, id).unwrap();
    id
}

fn drop_node(scene: &mut Scene, id: u32) {
    scene.detach(id).unwrap();
    scene.release(id).unwrap();
}

fn shape(scene: &mut Scene) -> u32 {
    made(scene, |scene, id| scene.create(id, super::Kind::Shape))
}

fn added(scene: &mut Scene, with: impl FnOnce(&mut Scene)) -> usize {
    let before = scene.count().unwrap();
    with(scene);
    let after = scene.count().unwrap();
    assert!(scene.held >= after, "{} of {after}", scene.held);

    after - before
}

fn fill_up_to(scene: &mut Scene, room: usize) {
    const MOST: usize = 1 << 16;

    let mut texts = (MAX_HELD - room - scene.count().unwrap()) / 384;
    while texts > 0 {
        let id = made(scene, Scene::create_text);
        let len = texts.min(MOST);
        scene.set_text(id, " ".repeat(len).as_bytes()).unwrap();
        texts -= len;
    }
    let left = MAX_HELD - scene.count().unwrap();
    assert!((room..room + 384).contains(&left), "{left} for {room}");
}

fn is_refused<T: std::fmt::Debug>(done: Result<T, Refused>) {
    let why = done.unwrap_err();
    assert!(why.contains("256 MiB"), "{why}");
}

struct Canvas(tvg::Tvg_Canvas, Vec<u32>);

impl Canvas {
    fn new(scene: &Scene) -> Self {
        let mut pixels = vec![0; (SIDE * SIDE) as usize];
        let canvas = unsafe {
            let canvas = tvg::tvg_swcanvas_create(tvg::Tvg_Engine_Option_TVG_ENGINE_OPTION_DEFAULT);
            let abgr = tvg::Tvg_Colorspace_TVG_COLORSPACE_ABGR8888;
            tvg::tvg_swcanvas_set_target(canvas, pixels.as_mut_ptr(), SIDE, SIDE, SIDE, abgr);
            tvg::tvg_canvas_add(canvas, scene.paint());
            canvas
        };

        Self(canvas, pixels)
    }

    fn draw(&mut self, scene: &mut Scene) -> Vec<u32> {
        scene.flush().unwrap();
        unsafe {
            tvg::tvg_canvas_update(self.0);
            tvg::tvg_canvas_draw(self.0, true);
            tvg::tvg_canvas_sync(self.0);
        }

        self.1.clone()
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe { tvg::tvg_canvas_destroy(self.0) };
    }
}

#[test]
fn all_that_a_script_has_the_player_hold_is_counted() {
    let _player = player();
    let (mut scene, _) = scene();
    let scene = &mut scene;
    assert_eq!(scene.count(), Ok(0));

    let file = stripes(1).len();
    let [a, b] = [(); 2].map(|()| made(scene, Scene::create_picture));
    let load =
        |id| move |scene: &mut Scene| assert_eq!(scene.load_picture(id, b"stripes 1"), Ok(true));
    assert_eq!(added(scene, load(a)), DECODED + file);
    assert_eq!(added(scene, load(b)), 0);

    let c = made(scene, Scene::create_picture);
    let set =
        |id, of: u8| move |scene: &mut Scene| scene.set_pixels(id, [8, 8], &[of; 256]).unwrap();
    assert_eq!(added(scene, set(c, 1)), 256);
    assert_eq!(added(scene, set(c, 2)), 0);
    let d = scene.reserve().unwrap();
    assert_eq!(added(scene, |scene| scene.duplicate(c, d).unwrap()), 0);
    assert_eq!(added(scene, set(d, 3)), 256);

    let path = shape(scene);
    let line = |scene: &mut Scene| {
        scene.move_to(path, [0.0; 2]).unwrap();
        scene.line_to(path, [1.0; 2]).unwrap();
        scene.cubic_to(path, [1.0; 6]).unwrap();
        scene.close(path).unwrap();
    };
    assert_eq!(added(scene, line), 5 * 16);
    assert_eq!(
        added(scene, |scene| scene
            .set_dash(path, &[1.0; 10], 0.0)
            .unwrap()),
        40
    );
    let copy = scene.reserve().unwrap();
    assert_eq!(
        added(scene, |scene| scene.duplicate(path, copy).unwrap()),
        5 * 16 + 40
    );

    let text = made(scene, Scene::create_text);
    let say = |scene: &mut Scene| scene.set_text(text, b"twelve bytes").unwrap();
    assert_eq!(added(scene, say), 12 * 384);

    let walk = LOTTIE.len();
    for size in [walk + 4 * walk, 4 * walk] {
        let id = made(scene, Scene::create_animation);
        let load = |scene: &mut Scene| _ = scene.load_animation(id, b"walk").unwrap().unwrap();
        assert_eq!(added(scene, load), size);
        let copy = scene.reserve().unwrap();
        assert_eq!(
            added(scene, |scene| scene.duplicate(id, copy).unwrap()),
            4 * walk
        );
    }
}

#[test]
fn the_images_of_an_animation_are_counted() {
    let _player = player();
    let (mut scene, _) = scene();
    let file = stripes(1).len();
    for name in ["inside", "beside"] {
        let json = asset(name).unwrap().len();
        let id = made(&mut scene, Scene::create_animation);
        let load =
            |scene: &mut Scene| _ = scene.load_animation(id, name.as_bytes()).unwrap().unwrap();
        let inside = json + 4 * json + DECODED + file;
        assert!(added(&mut scene, load).abs_diff(inside) <= 2, "{name}");
    }

    let id = made(&mut scene, Scene::create_animation);
    scene.load_animation(id, b"open").unwrap().unwrap();
    let slot = scene.find_slot(id, b"image", 2).unwrap().unwrap();
    let fill = |name: &'static str| {
        move |scene: &mut Scene| {
            assert_eq!(scene.set_slot_image(id, slot, name.as_bytes()), Ok(true));
        }
    };
    let first = added(&mut scene, fill("stripes 2"));
    assert!(
        (DECODED + 2 * file..DECODED + 2 * file + 100).contains(&first),
        "{first}"
    );
    assert_eq!(added(&mut scene, fill("stripes 2")), 0);
    assert_eq!(added(&mut scene, fill("stripes 3")), file);
    let copy = scene.reserve().unwrap();
    let json = asset("open").unwrap().len();
    let more = added(&mut scene, |scene| scene.duplicate(id, copy).unwrap());
    let shown = 4 * json + DECODED + file;
    assert_eq!(more, first - 2 * file - DECODED + file + DECODED + shown);
}

#[test]
fn a_font_is_counted_for_each_script() {
    let _player = player();
    let len = asset("Public.ttf").unwrap().len();
    for _ in 0..2 {
        let (mut scene, _) = scene();
        let id = made(&mut scene, Scene::create_text);
        for size in [len, 0] {
            let set = |scene: &mut Scene| scene.set_font(id, b"Public", 9.0).unwrap();
            assert_eq!(added(&mut scene, set), size);
        }
    }
}

#[test]
fn an_image_that_is_too_large_is_not_decoded() {
    let _player = player();
    let (mut scene, _) = scene();
    let id = made(&mut scene, Scene::create_picture);
    is_refused(scene.load_picture(id, b"bomb"));
    assert_eq!(scene.load_picture(id, b"none"), Ok(false));
    assert!(scene.held < 1_000);
}

#[test]
fn a_picture_that_no_node_shows_makes_room() {
    let _player = player();
    let (mut scene, asked) = scene();
    fill_up_to(&mut scene, 3 * DECODED + DECODED / 2);
    let names = [
        "stripes 1",
        "stripes 2",
        "stripes 3",
        "stripes 4",
        "stripes 5",
    ];

    let id = made(&mut scene, Scene::create_picture);
    let mut canvas = Canvas::new(&scene);
    let mut first = Vec::new();
    for _ in 0..3 {
        let round = names.map(|name| {
            assert_eq!(scene.load_picture(id, name.as_bytes()), Ok(true), "{name}");
            canvas.draw(&mut scene)
        });
        assert!(round.windows(2).all(|two| two[0] != two[1]));
        if first.is_empty() {
            first = round.to_vec();
        }
        assert!(round.iter().eq(&first), "decoded again it is another");
    }
    assert_eq!(*asked.borrow(), names);

    let more = [0, 1, 2].map(|_| made(&mut scene, Scene::create_picture));
    assert_eq!(scene.load_picture(more[0], names[0].as_bytes()), Ok(true));
    assert_eq!(scene.load_picture(more[1], names[1].as_bytes()), Ok(true));
    is_refused(scene.load_picture(more[2], names[2].as_bytes()));
}

#[test]
fn what_ended_makes_room() {
    const MOST: usize = 1 << 20;

    let _player = player();
    let (mut scene, _) = scene();
    fill_up_to(&mut scene, 3 * MOST);
    let pixels = vec![0xFF; MOST];
    let points = vec![1.0; 2 * MOST / 16];
    let verbs: Vec<u8> = std::iter::once(1).chain([2; MOST / 16 - 1]).collect();
    let words = "w".repeat(MOST / 384);
    let kinds: [(Make, Fill); 5] = [
        (Scene::create_picture, &|scene, id| {
            scene.set_pixels(id, [512; 2], &pixels)
        }),
        (
            |scene, id| scene.create(id, super::Kind::Shape),
            &|scene, id| scene.set_path(id, &verbs, &points),
        ),
        (
            |scene, id| scene.create(id, super::Kind::Shape),
            &|scene, id| scene.set_dash(id, &vec![1.0; MOST / 4], 0.0),
        ),
        (Scene::create_text, &|scene, id| {
            scene.set_text(id, words.as_bytes())
        }),
        (Scene::create_animation, &|scene, id| {
            scene.load_animation(id, b"beside").map(drop)
        }),
    ];
    for (nth, (make, fill)) in kinds.iter().enumerate() {
        for _ in 0..12 {
            let id = made(&mut scene, *make);
            fill(&mut scene, id).unwrap_or_else(|why| panic!("{nth}: {why}"));
            fill(&mut scene, id).unwrap_or_else(|why| panic!("{nth}: {why}"));
            drop_node(&mut scene, id);
            scene.work = super::FRAME_WORK;
        }
        let mut ids = Vec::new();
        let refused = (0..4).find_map(|_| {
            ids.push(made(&mut scene, *make));
            fill(&mut scene, ids[ids.len() - 1]).err()
        });
        is_refused(Err::<(), _>(
            refused.unwrap_or_else(|| panic!("{nth}: not refused")),
        ));
        for id in ids {
            drop_node(&mut scene, id);
        }
    }
}

#[test]
fn a_long_path_that_is_short_again_is_still_counted() {
    let _player = player();
    let (mut scene, _) = scene();
    let id = shape(&mut scene);
    let verbs: Vec<u8> = std::iter::once(1).chain([2; 999]).collect();
    let long = |scene: &mut Scene| scene.set_path(id, &verbs, &[1.0; 2000]).unwrap();
    assert_eq!(added(&mut scene, long), 16_000);
    let held = scene.held;
    for _ in 0..3 {
        scene.clear_path(id).unwrap();
        scene.rect(id, [0.0, 0.0, 9.0, 9.0, 1.0]).unwrap();
        long(&mut scene);
    }
    assert_eq!((scene.count(), scene.held), (Ok(16_000), held));

    let text = made(&mut scene, Scene::create_text);
    let say = |len: usize| move |scene: &mut Scene| scene.set_text(text, &vec![b'w'; len]).unwrap();
    assert_eq!(added(&mut scene, say(100)), 38_400);
    assert_eq!(added(&mut scene, say(1)), 0);
    assert_eq!(added(&mut scene, say(101)), 384);

    let picture = made(&mut scene, Scene::create_picture);
    scene.set_pixels(picture, [64; 2], &[1; 1 << 14]).unwrap();
    let before = scene.count().unwrap();
    scene.set_pixels(picture, [1; 2], &[1; 4]).unwrap();
    assert_eq!(scene.count(), Ok(before - (1 << 14) + 4));
}

#[test]
fn what_is_held_is_never_less_than_there_is() {
    let _player = player();
    let (mut scene, _) = scene();
    let scene = &mut scene;
    let mut seed = 7_u32;
    let mut next = |most: u32| {
        seed = seed.wrapping_mul(0x0019_660D).wrapping_add(0x3C6E_F35F);
        (seed >> 16) % most
    };
    let makes: [Make; 4] = [
        |scene, id| scene.create(id, super::Kind::Shape),
        Scene::create_text,
        Scene::create_picture,
        Scene::create_animation,
    ];
    let mut nodes: Vec<(usize, u32)> = Vec::new();
    for step in 0..3_000 {
        if nodes.is_empty() || next(4) == 0 {
            let kind = next(4) as usize;
            nodes.push((kind, made(scene, makes[kind])));
        }
        let at = next(nodes.len() as u32) as usize;
        let (kind, id) = nodes[at];
        let many = next(50);
        let name = format!("stripes {}", 1 + many % 5);
        match (next(8), kind) {
            (0, _) => {
                nodes.swap_remove(at);
                drop_node(scene, id);
            }
            (1, _) => {
                let copy = scene.reserve().unwrap();
                scene.duplicate(id, copy).unwrap();
                nodes.push((kind, copy));
                scene.add(1, copy).unwrap();
            }
            (2, 0) => scene.clear_path(id).unwrap(),
            (3, 0) => scene.set_dash(id, &vec![1.0; many as usize], 0.0).unwrap(),
            (4, 0) => scene.ellipse(id, [9.0; 4]).unwrap(),
            (_, 0) => (0..many).for_each(|_| scene.move_to(id, [1.0; 2]).unwrap()),
            (_, 1) => scene.set_text(id, &vec![b'w'; many as usize]).unwrap(),
            (2..5, 2) => assert_eq!(scene.load_picture(id, name.as_bytes()), Ok(true)),
            (_, 2) => {
                let pixels = vec![9; 4 * (many as usize + 1)];
                scene.set_pixels(id, [many + 1, 1], &pixels).unwrap();
            }
            (2..4, _) => _ = scene.load_animation(id, b"open").unwrap().unwrap(),
            _ => {
                if let Some(slot) = scene.find_slot(id, b"image", 2).unwrap() {
                    assert_eq!(scene.set_slot_image(id, slot, name.as_bytes()), Ok(true));
                }
            }
        }
        if step % 97 == 0 {
            scene.let_go();
        }
        if step % 50 == 0 {
            scene.flush().unwrap();
        }
        scene.work = super::FRAME_WORK;
        if scene.held > MAX_HELD / 2 {
            scene.held = scene.count().unwrap();
            if scene.held > MAX_HELD / 2 {
                for (_, id) in nodes.drain(..) {
                    drop_node(scene, id);
                }
            }
        }
        let count = scene.count().unwrap();
        assert!(scene.held >= count, "{step}: {} of {count}", scene.held);
    }
    let gradient = scene.reserve().unwrap();
    let along = Along::Line([0.0, 0.0, 1.0, 1.0]);
    assert_eq!(
        added(scene, |scene| scene
            .create_gradient(gradient, along)
            .unwrap()),
        0
    );
}
