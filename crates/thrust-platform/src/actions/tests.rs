use super::*;
use crate::GamepadState;

const JUMP: usize = 0;
const FIRE: usize = 1;
const HONK: usize = 2;
const WAYS: [usize; 4] = [3, 4, 5, 6];

fn actions() -> Actions {
    Actions::new(&[
        Action::new("jump").group(1).key(Key::Up).button(Button::South),
        Action::new("fire")
            .key(Key::Click)
            .key(Key::RightControl)
            .button(Button::RightTrigger),
        Action::new("honk").group(2).key(Key::Up).button(Button::South),
        Action::new("left").key(Key::Left).button(Button::TiltLeft),
        Action::new("right").key(Key::Right).button(Button::TiltRight),
        Action::new("back").key(Key::Back).button(Button::TiltDown),
        Action::new("ahead").key(Key::Forward).button(Button::TiltUp),
    ])
}

#[test]
fn keys_and_buttons_drive_actions() {
    let (mut actions, mut input) = (actions(), Input::default());
    input.set(Key::RightControl, true);
    actions.update(&input, 0.1);
    assert!(actions.pressed(FIRE) && actions.held(FIRE) && !actions.held(JUMP));
    input.end_frame();
    actions.update(&input, 0.1);
    assert!(!actions.pressed(FIRE) && (actions.seconds(FIRE) - 0.2).abs() < 1e-5);
    input.set(Key::RightControl, false);
    actions.update(&input, 0.1);
    assert!(actions.released(FIRE) && (actions.seconds(FIRE) - 0.2).abs() < 1e-5);
    let mut state = GamepadState::default();
    (state.left, state.triggers) = ([0.0, -1.0], [0.0, 0.3]);
    input.set_gamepad(0, Some(state));
    actions.update(&input, 0.1);
    assert!(!actions.held(FIRE) && actions.value(FIRE) > 0.2 && !actions.released(FIRE));
    assert_eq!(actions.plane(WAYS), [0.0, -1.0]);
    input.set(Key::Right, true);
    actions.update(&input, 0.1);
    let [x, y] = actions.plane(WAYS);
    assert!((x.hypot(y) - 1.0).abs() < 1e-5 && x > 0.7);
}

#[test]
fn a_new_key_is_taken_from_a_rival_and_does_not_act_at_once() {
    let (mut actions, mut input) = (actions(), Input::default());
    actions.ask(JUMP, Slot::Key(0));
    actions.update(&input, 0.1);
    assert_eq!(actions.answer(), Some(Answer::Waiting));
    input.set(Key::Click, true);
    actions.update(&input, 0.1);
    let taken_from = Some(FIRE);
    assert_eq!(actions.answer(), Some(Answer::Bound { taken_from }));
    assert!(!actions.pressed(JUMP) && !actions.held(JUMP));
    assert_eq!(actions.list()[FIRE].keys, [None, Some(Key::RightControl.into())]);
    input.end_frame();
    actions.update(&input, 0.1);
    assert!(!actions.held(JUMP) && actions.answer().is_none());
    input.set(Key::Click, false);
    actions.update(&input, 0.1);
    input.set(Key::Click, true);
    actions.update(&input, 0.1);
    assert!(actions.pressed(JUMP) && !actions.held(FIRE));
    assert_eq!(actions.bind_key(HONK, 0, Some(Key::Click.into())), None);
    actions.ask(HONK, Slot::Button(1));
    input.set(Key::Escape, true);
    actions.update(&input, 0.1);
    assert_eq!(actions.answer(), Some(Answer::Cancelled));
    actions.reset();
    assert_eq!(actions.list()[JUMP].keys[0], Some(Key::Up.into()));
}

#[test]
fn bindings_are_kept_as_text() {
    let (mut before, mut after) = (actions(), actions());
    before.bind_key(JUMP, 1, Some(Key::Semicolon.into()));
    before.bind_button(FIRE, 0, None);
    let text = before.save();
    assert!(after.load(&format!("{text}\nold\tA\tB\n")).is_ok());
    assert_eq!(after.list(), before.list());
    assert!(after.load("jump\tNo such key\tnone\tnone\tnone").is_err());
    assert_eq!(after.list(), before.list());
}

#[test]
fn names_are_unique_and_read_back() {
    for (key, name) in KEYS {
        assert_eq!(Key::from_name(name), Some(*key));
    }
    for (button, name) in BUTTONS {
        assert_eq!(Button::from_name(name), Some(*button));
    }
}

const SAVE: usize = 0;
const WALK: usize = 1;
const ALL: usize = 2;
const DUCK: usize = 3;
const LEAP: usize = 4;
const DASH: usize = 5;

fn combos() -> Actions {
    Actions::new(&[
        Action::new("save").keys(&[Key::Crouch, Key::Back]),
        Action::new("walk back").key(Key::Back),
        Action::new("save all").keys(&[Key::Crouch, Key::Sprint, Key::Back]),
        Action::new("duck").key(Key::Crouch),
        Action::new("leap").button(Button::South),
        Action::new("dash").buttons(&[Button::LeftTrigger, Button::South]),
    ])
}

fn after(actions: &mut Actions, input: &mut Input, changes: &[(Key, bool)]) -> [bool; 4] {
    input.end_frame();
    for (key, down) in changes {
        input.set(*key, *down);
    }
    actions.update(input, 0.1);
    [SAVE, WALK, ALL, DUCK].map(|action| actions.held(action))
}

#[test]
fn the_longest_combination_acts_alone() {
    let (mut actions, mut input) = (combos(), Input::default());
    let mut go = |changes: &[(Key, bool)]| after(&mut actions, &mut input, changes);
    assert_eq!(go(&[(Key::RightControl, true)]), [false; 4]);
    assert_eq!(go(&[(Key::Back, true)]), [true, false, false, false]);
    assert_eq!(go(&[(Key::RightControl, false)]), [false; 4]);
    assert_eq!(go(&[(Key::Back, false)]), [false; 4]);
    assert_eq!(go(&[(Key::Back, true)]), [false, true, false, false]);
    assert_eq!(go(&[(Key::Crouch, true)]), [false, true, false, true]);
    assert_eq!(
        go(&[(Key::Back, false), (Key::Sprint, true)]),
        [false, false, false, true]
    );
    assert_eq!(go(&[(Key::Back, true)]), [false, false, true, true]);
}

#[test]
fn a_combination_is_pressed_once_and_works_with_a_gamepad() {
    let (mut actions, mut input) = (combos(), Input::default());
    after(&mut actions, &mut input, &[(Key::Crouch, true)]);
    after(&mut actions, &mut input, &[(Key::Back, true)]);
    assert!(actions.pressed(SAVE) && !actions.pressed(WALK));
    after(&mut actions, &mut input, &[]);
    assert!(!actions.pressed(SAVE) && actions.held(SAVE));
    let mut state = GamepadState::default();
    state.triggers = [1.0, 0.0];
    input.set_gamepad(0, Some(state));
    actions.update(&input, 0.1);
    state.set(Button::South, true);
    input.set_gamepad(0, Some(state));
    actions.update(&input, 0.1);
    assert!(actions.pressed(DASH) && !actions.held(LEAP));
}

#[test]
fn a_player_binds_a_combination_or_the_lead_alone() {
    let (mut actions, mut input) = (combos(), Input::default());
    actions.ask(WALK, Slot::Key(0));
    after(&mut actions, &mut input, &[(Key::RightControl, true)]);
    assert_eq!(actions.answer(), Some(Answer::Waiting));
    after(&mut actions, &mut input, &[(Key::Back, true)]);
    let taken_from = Some(SAVE);
    assert_eq!(actions.answer(), Some(Answer::Bound { taken_from }));
    let bound = actions.list()[WALK].keys[0].unwrap();
    assert_eq!(bound, Combo::new(&[Key::RightControl, Key::Back]));
    after(
        &mut actions,
        &mut input,
        &[(Key::RightControl, false), (Key::Back, false)],
    );
    actions.ask(WALK, Slot::Key(1));
    after(&mut actions, &mut input, &[(Key::LeftAlt, true)]);
    after(&mut actions, &mut input, &[(Key::LeftAlt, false)]);
    assert_eq!(actions.list()[WALK].keys[1], Some(Key::LeftAlt.into()));
    let text = actions.save();
    let mut read = combos();
    read.load(&text).unwrap();
    thrust_counting::harm_text(&text, 5000, 1 << 24, |text| {
        let _ = combos().load(text);
    });
    assert_eq!(read.list(), actions.list());
    assert!(text.contains("Right Ctrl & S\tLeft Alt"));
}
