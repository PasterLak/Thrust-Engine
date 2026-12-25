use super::{Button, GAMEPADS, GamepadState, RUMBLE_REFRESH, Rumble};
use crate::web::since_page_start;
use js_sys::{Array, Function, Object, Reflect};
use std::time::Duration;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{Gamepad, GamepadButton, GamepadMappingType};

const BUTTONS: [Button; 17] = [
    Button::South,
    Button::East,
    Button::West,
    Button::North,
    Button::LeftShoulder,
    Button::RightShoulder,
    Button::LeftTrigger,
    Button::RightTrigger,
    Button::Select,
    Button::Start,
    Button::LeftStick,
    Button::RightStick,
    Button::PadUp,
    Button::PadDown,
    Button::PadLeft,
    Button::PadRight,
    Button::Guide,
];
const TRIGGERS: [usize; 2] = [6, 7];

#[derive(Default)]
struct Motor {
    levels: [u16; 2],
    until: Duration,
}

#[derive(Default)]
pub(crate) struct Pads {
    found: [Option<Gamepad>; GAMEPADS],
    motors: [Motor; GAMEPADS],
}

fn read(pad: &Gamepad) -> GamepadState {
    let axes = pad.axes();
    let axis = |place: u32| axes.get(place).as_f64().unwrap_or(0.0) as f32;
    let mut state = GamepadState {
        left: [axis(0), -axis(1)],
        right: [axis(2), -axis(3)],
        ..GamepadState::default()
    };
    for (place, input) in pad.buttons().iter().enumerate().take(BUTTONS.len()) {
        let input: GamepadButton = input.unchecked_into();
        match TRIGGERS.iter().position(|trigger| *trigger == place) {
            Some(side) => state.triggers[side] = input.value() as f32,
            None => state.set(BUTTONS[place], input.pressed()),
        }
    }
    state
}

fn shake(pad: &Gamepad, [strong, weak]: [u16; 2]) -> Result<(), JsValue> {
    let motor = Reflect::get(pad, &"vibrationActuator".into())?;
    if motor.is_null() || motor.is_undefined() {
        return Ok(());
    }
    let level = |level: u16| JsValue::from(f64::from(level) / f64::from(u16::MAX));
    let effect = Object::new();
    let length = RUMBLE_REFRESH.as_millis() as f64 * 2.0;
    for (name, value) in [
        ("duration", length.into()),
        ("strongMagnitude", level(strong)),
        ("weakMagnitude", level(weak)),
    ] {
        Reflect::set(&effect, &name.into(), &value)?;
    }
    let play: Function = Reflect::get(&motor, &"playEffect".into())?.dyn_into()?;
    let _playing = play.call2(&motor, &"dual-rumble".into(), &effect)?;
    Ok(())
}

impl Pads {
    pub(crate) fn poll(&mut self) -> [Option<GamepadState>; GAMEPADS] {
        self.found = Default::default();
        let pads = web_sys::window().and_then(|window| window.navigator().get_gamepads().ok());
        let usable = |pad: &Gamepad| pad.connected() && pad.mapping() == GamepadMappingType::Standard;
        for pad in pads.iter().flat_map(Array::iter).filter(JsValue::is_truthy) {
            let pad: Gamepad = pad.unchecked_into();
            if let Some(slot) = self.found.get_mut(pad.index() as usize) {
                *slot = Some(pad).filter(usable);
            }
        }
        self.found.each_ref().map(|pad| pad.as_ref().map(read))
    }

    pub(crate) fn rumble(&mut self, slot: usize, wanted: Rumble) {
        let (Some(Some(pad)), Some(motor)) = (self.found.get(slot), self.motors.get_mut(slot)) else {
            return;
        };
        let (now, levels) = (since_page_start(), wanted.levels());
        if levels == motor.levels && (levels == [0; 2] || now < motor.until) {
            return;
        }
        (motor.levels, motor.until) = (levels, now + RUMBLE_REFRESH);
        let _ = shake(pad, levels);
    }
}
