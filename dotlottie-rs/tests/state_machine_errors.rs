#![cfg(feature = "state-machines")]

use dotlottie_rs::state_machine::{Error, OpenUrlPolicy};
use dotlottie_rs::{ColorSpace, Player, StateMachineEngineStatus};

const ANIMATION: &str = include_str!("../assets/animations/lottie/bezier_path.json");

fn player() -> Player {
    let mut player = Player::new();
    player.set_sw_target(64, 64, ColorSpace::ABGR8888).unwrap();
    player.load_animation_data(ANIMATION).unwrap();
    player
}

fn definition(initial: &str, states: &str) -> String {
    format!(r#"{{"initial": "{initial}", "states": [{states}], "inputs": [], "interactions": []}}"#)
}

const TWO_STATES: &str = r#"
    {"name": "first", "type": "PlaybackState", "animation": "", "transitions": []},
    {"name": "second", "type": "PlaybackState", "animation": "", "transitions": []}"#;

#[test]
fn start_without_states_has_no_initial_state() {
    let mut player = player();
    let mut sm = player
        .state_machine_load_data(&definition("", ""))
        .expect("an empty definition loads");

    assert_eq!(
        sm.start(&OpenUrlPolicy::default()),
        Err(Error::NoInitialState)
    );
    assert_eq!(sm.status, StateMachineEngineStatus::Stopped);
}

#[test]
fn start_with_an_initial_state_that_does_not_exist() {
    let mut player = player();
    let mut sm = player
        .state_machine_load_data(&definition("nowhere", TWO_STATES))
        .expect("the definition loads");

    assert_eq!(
        sm.start(&OpenUrlPolicy::default()),
        Err(Error::StateNotFound)
    );
}

#[test]
fn reset_input_says_why_nothing_was_reset() {
    let inputs = r#"{"initial": "first", "states": [
        {"name": "first", "type": "PlaybackState", "animation": "", "transitions": []}
    ], "inputs": [{"type": "Numeric", "name": "rating", "value": 3.0}], "interactions": []}"#;
    let mut player = player();
    let mut sm = player.state_machine_load_data(inputs).unwrap();

    assert_eq!(
        sm.reset_input("rating", true, false),
        Err(Error::NotRunningError)
    );

    sm.start(&OpenUrlPolicy::default()).unwrap();
    sm.set_numeric_input("rating", 5.0, true, false).unwrap();

    assert_eq!(
        sm.reset_input("missing", true, false),
        Err(Error::InputNotFound)
    );
    assert_eq!(sm.get_numeric_input("rating"), Some(5.0));

    assert_eq!(sm.reset_input("rating", true, false), Ok(()));
    assert_eq!(sm.get_numeric_input("rating"), Some(3.0));
}
