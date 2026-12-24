use super::*;

const XBOX: u32 = 0x045e;
const XBOX_KEYS: &str = "7cdb000000000000 0 0 0 0";
const XBOX_AXES: &str = "3003f";

fn decoder(vendor: u32, axes: &str) -> Decoder {
    let mut decoder = Decoder::new(vendor, layout(|code| has_bit(axes, code)));
    for (index, axis) in decoder.axes.iter_mut().enumerate() {
        (axis.low, axis.high) = match index {
            LEFT_TRIGGER | RIGHT_TRIGGER => (0, 1023),
            HAT_X | HAT_Y => (-1, 1),
            _ => (-32768, 32767),
        };
        axis.set(0);
    }
    decoder
}

fn held(state: GamepadState, button: Button) -> bool {
    state.buttons & button.bit() != 0
}

#[test]
fn requests_match_the_kernel_header() {
    assert_eq!(read_request(0x18, KEY_BYTES), 0x8060_4518);
    assert_eq!(read_request(0x45, 24), 0x8018_4545);
}

#[test]
#[cfg(target_pointer_width = "64")]
fn effects_have_the_layout_of_the_kernel() {
    assert_eq!(effect_request(), 0x4030_4580);
    let bytes = effect(-1, [0x1234, 0x5678]);
    let at = |place: usize| u16::from_ne_bytes([bytes[place], bytes[place + 1]]);
    assert_eq!([0, 2, 10, 16, 18].map(at), [0x50, 0xffff, 1000, 0x1234, 0x5678]);
    let bytes = play(3, true);
    assert_eq!(bytes[STAMP..], [0x15, 0, 3, 0, 1, 0, 0, 0]);
}

#[test]
#[cfg(target_pointer_width = "64")]
fn capabilities_tell_gamepads_from_keyboards() {
    assert!(has_bit(XBOX_KEYS, BTN_SOUTH));
    let keyboard = "402000000 3803078f800d001 feffffdfffefffff fffffffffffffffe";
    assert!(!has_bit(keyboard, BTN_SOUTH));
    assert!(!has_bit("", BTN_SOUTH));
}

#[test]
fn axes_follow_the_kind_of_gamepad() {
    let xbox = layout(|code| has_bit(XBOX_AXES, code));
    assert_eq!(xbox[RIGHT_X..=RIGHT_TRIGGER], [3, 4, 2, 5].map(Some));
    let bluetooth = layout(|code| [0, 1, 2, 5, 9, 10, 16, 17].contains(&code));
    assert_eq!(bluetooth[RIGHT_X..=RIGHT_TRIGGER], [2, 5, 10, 9].map(Some));
}

#[test]
fn events_become_a_state() {
    let mut decoder = decoder(XBOX, XBOX_AXES);
    let mut bytes = Vec::new();
    for (kind, code, value) in [
        (EV_KEY, BTN_SOUTH, 1),
        (EV_ABS, ABS_X, 32767),
        (EV_ABS, ABS_Y, -32768),
        (EV_ABS, ABS_RZ, 1023),
        (EV_ABS, ABS_HAT_X, -1),
        (EV_SYN, 0, 0),
    ] {
        bytes.extend([0; STAMP]);
        bytes.extend(kind.to_ne_bytes());
        bytes.extend(code.to_ne_bytes());
        bytes.extend(i32::to_ne_bytes(value));
    }
    decoder.events(&bytes);
    let state = decoder.take();
    assert!(held(state, Button::South) && held(state, Button::PadLeft));
    assert!(!held(state, Button::PadRight) && !held(state, Button::PadUp));
    assert_eq!((state.left, state.triggers), ([1.0, 1.0], [0.0, 1.0]));
}

#[test]
fn a_tap_between_two_frames_is_seen_once() {
    let mut decoder = decoder(XBOX, XBOX_AXES);
    decoder.event(EV_KEY, BTN_SOUTH, 1);
    decoder.event(EV_KEY, BTN_SOUTH, 0);
    assert!(held(decoder.take(), Button::South));
    assert!(!held(decoder.take(), Button::South));
}

#[test]
fn upper_buttons_are_named_by_place() {
    for (vendor, expected) in [(XBOX, Button::West), (SONY, Button::North)] {
        let mut decoder = decoder(vendor, XBOX_AXES);
        decoder.event(EV_KEY, 0x133, 1);
        assert!(held(decoder.take(), expected), "{vendor:x}");
    }
}

#[test]
fn a_missing_stick_stays_centered() {
    let mut decoder = decoder(XBOX, "30003");
    let state = decoder.take();
    assert_eq!((state.right, state.triggers), ([0.0; 2], [0.0; 2]));
}

#[test]
fn trigger_buttons_only_count_without_a_trigger_axis() {
    let mut analog = decoder(SONY, XBOX_AXES);
    analog.event(EV_KEY, 0x138, 1);
    analog.event(EV_ABS, ABS_Z, 30);
    let state = analog.take();
    assert!(state.triggers[0] < 0.05 && !held(state, Button::LeftTrigger));
    let mut digital = decoder(NINTENDO, "3001b");
    digital.event(EV_KEY, 0x138, 1);
    let state = digital.take();
    assert!(state.triggers == [1.0, 0.0] && held(state, Button::LeftTrigger));
}
