use dotlottie_rs::{ColorSpace, Mode, Player, PlayerEvent, Segment};
use std::ffi::CString;

mod test_utils;
use crate::test_utils::{HEIGHT, WIDTH};

#[cfg(test)]
mod tests {
    use super::*;

    // Markers: bird 0..22, explosion 22..33, feather 33..110, at 25 fps.
    const PIGEON: &[u8] =
        include_bytes!("../assets/statemachines/normal_usecases/sm_exploding_pigeon.lottie");
    // Every pose is a marker one frame long.
    const POSES: &[u8] =
        include_bytes!("../assets/statemachines/normal_usecases/tween_poses.lottie");
    const BIRD: Segment = Segment {
        start: 0.0,
        end: 22.0,
    };

    fn load(data: &[u8]) -> Player {
        let mut player = Player::new();
        player
            .set_sw_target(WIDTH, HEIGHT, ColorSpace::ABGR8888)
            .unwrap();
        player.load_dotlottie_data(data).unwrap();
        player
    }

    fn marker(name: &str, player: &mut Player) {
        player.set_marker(Some(&CString::new(name).unwrap()));
    }

    /// Plays for `ticks` and returns the frames shown, the loops and the completions.
    fn run(player: &mut Player, ticks: usize, dt: f32) -> (Vec<f32>, usize, usize) {
        while player.poll_event().is_some() {}
        let (mut frames, mut loops, mut completes) = (vec![], 0, 0);
        for _ in 0..ticks {
            player.tick(dt).unwrap();
            frames.push(player.current_frame());
            while let Some(event) = player.poll_event() {
                match event {
                    PlayerEvent::Loop { .. } => loops += 1,
                    PlayerEvent::Complete => completes += 1,
                    _ => {}
                }
            }
        }
        (frames, loops, completes)
    }

    fn max(frames: &[f32]) -> f32 {
        frames.iter().copied().fold(f32::MIN, f32::max)
    }

    #[test]
    fn a_loop_shows_every_frame_but_the_end() {
        for use_marker in [true, false] {
            for interpolate in [true, false] {
                let mut player = load(PIGEON);
                player.set_use_frame_interpolation(interpolate);
                player.set_loop(true);
                if use_marker {
                    marker("bird", &mut player);
                } else {
                    player.set_segment(Some(BIRD)).unwrap();
                }
                player.play().unwrap();

                // 100 ticks a second are 4 to a frame, so 88 to a loop.
                let (frames, loops, completes) = run(&mut player, 880, 10.0);

                let case = format!("marker {use_marker}, interpolate {interpolate}");
                let last = if interpolate { 21.75 } else { 21.0 };
                assert_eq!(max(&frames), last, "{case}");
                assert_eq!((loops, completes), (10, 0), "{case}");
            }
        }
    }

    #[test]
    fn no_mode_shows_the_end() {
        for mode in [
            Mode::Forward,
            Mode::Reverse,
            Mode::Bounce,
            Mode::ReverseBounce,
        ] {
            for looping in [true, false] {
                let mut player = load(PIGEON);
                player.set_mode(mode);
                player.set_loop(looping);
                player.set_segment(Some(BIRD)).unwrap();
                player.play().unwrap();

                let (frames, _, completes) = run(&mut player, 300, 16.0);
                assert!(max(&frames) < 22.0, "{mode:?}, looping {looping}");
                assert_eq!(completes, usize::from(!looping), "{mode:?}");
            }
        }
    }

    #[test]
    fn playing_once_rests_one_frame_before_the_end() {
        let mut player = load(PIGEON);
        marker("explosion", &mut player);
        player.play().unwrap();

        let (_, loops, completes) = run(&mut player, 100, 16.0);
        assert_eq!(player.current_frame(), 32.0);
        assert!(player.is_complete());
        assert_eq!((loops, completes), (0, 1));
    }

    #[test]
    fn counted_loops_report_each_loop_and_one_completion() {
        let mut player = load(PIGEON);
        player.set_loop(true);
        player.set_loop_count(3);
        player.set_segment(Some(BIRD)).unwrap();
        player.play().unwrap();

        let (frames, loops, completes) = run(&mut player, 500, 10.0);
        assert!(max(&frames) < 22.0);
        assert_eq!((loops, completes), (3, 1));
    }

    #[test]
    fn a_one_frame_marker_holds_its_frame_and_completes() {
        for mode in [
            Mode::Forward,
            Mode::Reverse,
            Mode::Bounce,
            Mode::ReverseBounce,
        ] {
            let mut player = load(POSES);
            player.set_mode(mode);
            marker("pose_up", &mut player);
            player.render().unwrap();
            player.play().unwrap();

            let (frames, _, completes) = run(&mut player, 50, 16.0);
            assert!(frames.iter().all(|frame| *frame == 30.0), "{mode:?}");
            assert_eq!(completes, 1, "{mode:?}");
        }
    }

    #[test]
    fn a_marker_without_duration_holds_its_frame() {
        let json = include_str!("../assets/animations/lottie/test.json");
        let mut animation: String = json.to_owned();
        let at = animation.find("\"markers\"").unwrap();
        let open = at + animation[at..].find('[').unwrap() + 1;
        animation.insert_str(open, r#"{"cm":"still","tm":12,"dr":0},"#);

        for looping in [true, false] {
            let mut player = Player::new();
            player
                .set_sw_target(WIDTH, HEIGHT, ColorSpace::ABGR8888)
                .unwrap();
            player.load_animation_data(&animation).unwrap();
            player.set_loop(looping);
            marker("still", &mut player);
            player.play().unwrap();

            let (frames, loops, _) = run(&mut player, 50, 16.0);
            assert!(frames.iter().all(|frame| *frame == 12.0));
            assert!(loops <= 1, "{loops} loops");
        }
    }
}
