use std::sync::OnceLock;

use crate::script::{Assets, Script, ScriptError};
use crate::{ColorSpace, Fit, Layout, Player};

#[path = "../../../tests/script/guest.rs"]
mod guest;

const LOTTIE: &str = include_str!("../../../assets/animations/lottie/test.json");
const FRAME: f32 = 1000.0 / 60.0;

fn guest(has_simd: bool) -> &'static [u8] {
    static BUILT: [OnceLock<Vec<u8>>; 2] = [OnceLock::new(), OnceLock::new()];
    BUILT[usize::from(has_simd)].get_or_init(|| guest::build(has_simd))
}

fn player() -> Player {
    let mut player = Player::new();
    player
        .set_sw_target(200, 200, ColorSpace::ABGR8888)
        .unwrap();
    let _ = player.set_layout(Layout::new(Fit::None, [0.0, 0.0]));
    player
}

#[test]
fn a_script_is_drawn_in_its_place_without_an_update() {
    let mut player = Player::new();
    let mut resized = |side: u32, is_loaded: bool| {
        player
            .set_sw_target(side, side, ColorSpace::ABGR8888)
            .unwrap();
        if !is_loaded {
            player
                .load_script_data(guest(false), guest::IDLE, 100.0)
                .unwrap();
        }
        player.render().unwrap();
        let drawn = player.pixels().to_vec();
        assert!(drawn.iter().any(|&pixel| pixel != 0));

        player.tick(0.0).unwrap();
        assert!(
            drawn == player.pixels(),
            "{side}, loaded before: {is_loaded}"
        );
    };
    resized(200, false);
    resized(300, true);
    resized(100, true);
}

#[test]
fn a_script_runs_over_an_animation_that_is_still() {
    let mut player = player();
    player.load_animation_data(LOTTIE).unwrap();
    player.tick(FRAME).unwrap();
    let before = player.pixels().to_vec();

    player
        .load_script_data(guest(false), guest::MOVE, 100.0)
        .unwrap();
    assert!(player.tick(FRAME).unwrap());
    let first = player.pixels().to_vec();
    assert!(before != first);
    assert!(player.tick(1000.0).unwrap());
    assert!(first != player.pixels());

    player
        .load_script_data(guest(false), guest::STILL, 100.0)
        .unwrap();
    assert!(player.tick(FRAME).unwrap());
    assert!(!player.tick(FRAME).unwrap());
}

#[test]
fn a_script_that_does_not_return_leaves_the_animation_playing() {
    let mut player = player();
    player.set_autoplay(true);
    player.load_animation_data(LOTTIE).unwrap();
    for scene in [guest::ENDLESS, guest::FLOOD] {
        player.load_script_data(guest(false), scene, 1.0).unwrap();
        player.tick(FRAME).unwrap();
        assert_eq!(player.script_error(), Some(&ScriptError::OutOfFuel));

        let before = player.current_frame();
        player.tick(200.0).unwrap();
        assert!(player.current_frame() != before);
    }
}

#[test]
fn a_script_that_fails_leaves_the_player_whole() {
    let mut player = player();
    player.load_animation_data(LOTTIE).unwrap();
    for scene in [guest::RECURSE, guest::WILD, guest::REFUSED, guest::HOARD] {
        player.load_script_data(guest(false), scene, 1.0).unwrap();
        player.tick(FRAME).unwrap();
        let error = player.script_error();
        let is_right = match error {
            Some(ScriptError::Trap(_)) => [guest::RECURSE, guest::WILD].contains(&scene),
            Some(ScriptError::Refused(_)) => [guest::REFUSED, guest::HOARD].contains(&scene),
            _ => false,
        };
        assert!(is_right, "{scene}: {error:?}");

        player
            .load_script_data(guest(false), guest::MOVE, 100.0)
            .unwrap();
        assert!(player.tick(FRAME).unwrap());
        assert_eq!(player.script_error(), None);
    }
}

fn particles(player: &mut Player) -> Vec<u32> {
    for _ in 0..30 {
        player.tick(FRAME).unwrap();
    }
    player.pixels().to_vec()
}

#[test]
fn scalar_and_simd_draw_the_same() {
    let drawn = [false, true].map(|has_simd| {
        let mut player = player();
        player
            .load_script_data(guest(has_simd), guest::PARTICLES, 200.0)
            .unwrap();
        particles(&mut player)
    });
    assert!(drawn[0].iter().any(|&pixel| pixel != 0));
    assert!(drawn[0] == drawn[1]);
}

#[test]
fn scripts_run_on_any_thread() {
    struct Sent(Script);
    unsafe impl Send for Sent {}

    let _player = player();
    let wasm = guest(false);
    let load = || Script::load(wasm, [guest::PARTICLES, 200.0], Assets::default()).unwrap();
    let run = |script: &mut Script| (0..30).all(|_| script.update(0.016) == Ok(true));
    let found = |script: &mut Script| -> Vec<Option<u32>> {
        let mut at =
            |nth| script.scene(|scene| scene.pick([nth % 80, nth / 80].map(|of| 10.0 * of as f32)));
        (0..80 * 80).map(|nth: u32| at(nth).unwrap()).collect()
    };

    let mut alone = load();
    assert!(run(&mut alone));
    let expected = found(&mut alone);
    assert!(expected.iter().any(Option::is_some));
    let ran: Vec<Sent> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..4)
            .map(|_| {
                let sent = Sent(load());
                scope.spawn(move || {
                    let mut sent = sent;
                    assert!(run(&mut sent.0) && run(&mut load()));
                    sent
                })
            })
            .collect();
        threads.into_iter().map(|of| of.join().unwrap()).collect()
    });
    for mut sent in ran {
        assert!(found(&mut sent.0) == expected);
    }
}
