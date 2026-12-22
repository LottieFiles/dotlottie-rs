use dotlottie_rs::{player::Error, set_threads, threads, ColorSpace, Player};

const SIZE: u32 = 64;

#[test]
fn threads_are_set_for_the_engine_not_per_player() {
    assert_eq!(threads(), 0, "single-threaded unless asked otherwise");

    assert_eq!(set_threads(4), Ok(()));
    assert_eq!(threads(), 4);

    let mut player = Player::new();
    player
        .set_sw_target(SIZE, SIZE, ColorSpace::ABGR8888)
        .unwrap();
    player
        .load_dotlottie_data(include_bytes!(
            "../assets/animations/dotlottie/v2/pigeon.lottie"
        ))
        .unwrap();

    assert!(player.total_frames() > 0.0);
    player.set_frame(10.0).unwrap();
    player.render().unwrap();
    assert!(player.pixels().iter().any(|&pixel| pixel != 0));

    assert_eq!(set_threads(4), Ok(()), "the count it already has is fine");
    assert_eq!(set_threads(2), Err(Error::InsufficientCondition));
    assert_eq!(threads(), 4);

    let other = Player::new();
    assert_eq!(set_threads(2), Err(Error::InsufficientCondition));

    drop(other);
    drop(player);
    assert_eq!(
        set_threads(2),
        Ok(()),
        "no players left: the next engine start uses it"
    );
    assert_eq!(threads(), 2);
}
