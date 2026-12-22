use dotlottie_rs::{ColorSpace, Player};
use std::ffi::CString;

mod test_utils;
use crate::test_utils::{HEIGHT, WIDTH};

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_JSON: &str = include_str!("../assets/animations/lottie/test.json");

    #[test]
    fn pixels_are_empty_until_a_target_is_set() {
        let mut player = Player::new();
        assert!(player.pixels().is_empty());

        player
            .set_sw_target(WIDTH, HEIGHT, ColorSpace::ABGR8888)
            .unwrap();
        assert_eq!(player.pixels().len(), (WIDTH * HEIGHT) as usize);
        assert!(player.pixels().iter().all(|pixel| *pixel == 0));
    }

    #[test]
    fn pixels_hold_what_was_rendered() {
        let mut player = Player::new();
        player
            .set_sw_target(WIDTH, HEIGHT, ColorSpace::ABGR8888)
            .unwrap();

        let path = CString::new("assets/animations/lottie/test.json").unwrap();
        player.load_animation_path(&path).unwrap();
        player.set_frame(10.0).unwrap();
        player.render().unwrap();

        assert_eq!(player.pixels().len(), (WIDTH * HEIGHT) as usize);
        assert!(player.pixels().iter().any(|pixel| *pixel != 0));
    }

    #[test]
    fn pixels_match_a_caller_owned_target() {
        let mut owned = Player::new();
        owned
            .set_sw_target(WIDTH, HEIGHT, ColorSpace::ABGR8888)
            .unwrap();

        let mut pixels: Vec<u32> = vec![0; (WIDTH * HEIGHT) as usize];
        let mut raw = Player::new();
        unsafe {
            raw.set_sw_target_raw(
                pixels.as_mut_slice(),
                WIDTH,
                WIDTH,
                HEIGHT,
                ColorSpace::ABGR8888,
            )
            .unwrap();
        }

        for player in [&mut owned, &mut raw] {
            player.load_animation_data(TEST_JSON).unwrap();
            player.set_frame(10.0).unwrap();
            player.render().unwrap();
        }

        assert!(raw.pixels().is_empty());
        drop(raw);
        assert!(owned.pixels() == pixels.as_slice());
    }

    #[test]
    fn same_pixel_count_keeps_the_buffer() {
        let mut player = Player::new();
        player.set_sw_target(64, 32, ColorSpace::ABGR8888).unwrap();
        let first = player.pixels().as_ptr();

        player.set_sw_target(64, 32, ColorSpace::ARGB8888).unwrap();
        assert_eq!(player.pixels().as_ptr(), first);

        player.set_sw_target(32, 64, ColorSpace::ABGR8888).unwrap();
        assert_eq!(player.pixels().as_ptr(), first);
        assert_eq!(player.pixels().len(), 32 * 64);
    }

    #[test]
    fn resizing_draws_into_a_buffer_of_the_new_size() {
        let mut player = Player::new();
        player.set_sw_target(64, 64, ColorSpace::ABGR8888).unwrap();
        player.load_animation_data(TEST_JSON).unwrap();
        player.set_frame(10.0).unwrap();
        player.render().unwrap();
        assert!(player.pixels().iter().any(|pixel| *pixel != 0));

        for size in [200, 16, 64] {
            player
                .set_sw_target(size, size, ColorSpace::ABGR8888)
                .unwrap();
            assert_eq!(player.pixels().len(), (size * size) as usize);
            player.render().unwrap();
            assert!(player.pixels().iter().any(|pixel| *pixel != 0));
        }
    }

    #[test]
    fn a_caller_owned_target_releases_the_pixels() {
        let mut player = Player::new();
        player.set_sw_target(64, 64, ColorSpace::ABGR8888).unwrap();
        assert_eq!(player.pixels().len(), 64 * 64);

        let mut pixels: Vec<u32> = vec![0; 64 * 64];
        unsafe {
            player
                .set_sw_target_raw(pixels.as_mut_slice(), 64, 64, 64, ColorSpace::ABGR8888)
                .unwrap();
        }
        assert!(player.pixels().is_empty());

        player.load_animation_data(TEST_JSON).unwrap();
        player.set_frame(10.0).unwrap();
        player.render().unwrap();
        drop(player);
        assert!(pixels.iter().any(|pixel| *pixel != 0));
    }

    #[test]
    fn set_sw_target_rejects_sizes_it_cannot_hold() {
        use dotlottie_rs::player::Error::InvalidParameter;

        let mut player = Player::new();
        for (width, height) in [(0, 64), (64, 0), (u32::MAX, u32::MAX)] {
            assert_eq!(
                player.set_sw_target(width, height, ColorSpace::ABGR8888),
                Err(InvalidParameter)
            );
        }
        assert!(player.pixels().is_empty());

        player.set_sw_target(64, 64, ColorSpace::ABGR8888).unwrap();
        assert_eq!(
            player.set_sw_target(u32::MAX, u32::MAX, ColorSpace::ABGR8888),
            Err(InvalidParameter)
        );
        assert_eq!(player.pixels().len(), 64 * 64);
    }

    #[test]
    fn set_sw_target_raw_rejects_overflowing_size() {
        let mut player = Player::new();
        let mut buffer: Vec<u32> = vec![0; 16];
        assert_eq!(
            unsafe {
                player.set_sw_target_raw(
                    buffer.as_mut_slice(),
                    65536,
                    65536,
                    65536,
                    ColorSpace::ABGR8888,
                )
            },
            Err(dotlottie_rs::player::Error::InvalidParameter)
        );
        assert_eq!(
            unsafe {
                player.set_sw_target_raw(
                    std::ptr::slice_from_raw_parts_mut(std::ptr::null_mut(), 16),
                    4,
                    4,
                    4,
                    ColorSpace::ABGR8888,
                )
            },
            Err(dotlottie_rs::player::Error::InvalidParameter)
        );
    }

    #[test]
    fn players_share_one_buffer_with_stride() {
        const CANVAS_WIDTH: usize = 200;
        const REGION_WIDTH: usize = 80;
        let height = HEIGHT as usize;

        let region = |canvas: &[u32], x: usize| -> Vec<u32> {
            (0..height)
                .flat_map(|y| canvas[y * CANVAS_WIDTH + x..][..REGION_WIDTH].to_vec())
                .collect()
        };

        let mut canvas: Vec<u32> = vec![0; CANVAS_WIDTH * height];
        let region_len = (height - 1) * CANVAS_WIDTH + REGION_WIDTH;
        let canvas_ptr = canvas.as_mut_ptr();

        let mut players = Vec::new();
        for x in [10, 110] {
            let mut player = Player::new();
            unsafe {
                player
                    .set_sw_target_raw(
                        std::ptr::slice_from_raw_parts_mut(canvas_ptr.add(x), region_len),
                        CANVAS_WIDTH as u32,
                        REGION_WIDTH as u32,
                        HEIGHT,
                        ColorSpace::ABGR8888,
                    )
                    .unwrap();
            }
            player
                .set_background(dotlottie_rs::Rgba::new(255, 0, 0, 255))
                .unwrap();
            player.load_animation_data(TEST_JSON).unwrap();
            players.push(player);
        }

        for frame in [1.0, 10.0, 20.0] {
            players[0].set_frame(frame).unwrap();
            players[0].render().unwrap();
            let left = region(&canvas, 10);

            players[1].set_frame(frame + 5.0).unwrap();
            players[1].render().unwrap();
            assert_eq!(left, region(&canvas, 10));
        }

        drop(players);
        for (i, pixel) in canvas.iter().enumerate() {
            let x = i % CANVAS_WIDTH;
            let inside = (10..90).contains(&x) || (110..190).contains(&x);
            assert_eq!(*pixel != 0, inside, "pixel at column {x}");
        }
    }

    #[test]
    fn set_sw_target_raw_rejects_invalid_region() {
        let mut player = Player::new();
        let mut buffer: Vec<u32> = vec![0; 8 * 3 + 4];

        assert_eq!(
            unsafe {
                player.set_sw_target_raw(buffer.as_mut_slice(), 4, 8, 4, ColorSpace::ABGR8888)
            },
            Err(dotlottie_rs::player::Error::InvalidParameter)
        );
        assert_eq!(
            unsafe {
                player.set_sw_target_raw(buffer.as_mut_slice(), 8, 4, 5, ColorSpace::ABGR8888)
            },
            Err(dotlottie_rs::player::Error::InvalidParameter)
        );
        assert_eq!(
            unsafe {
                player.set_sw_target_raw(buffer.as_mut_slice(), 8, 4, 4, ColorSpace::ABGR8888)
            },
            Ok(())
        );
    }
}
