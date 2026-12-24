#![allow(unsafe_code)]

use super::{Button, GAMEPADS, GamepadState, Rumble};
use objc2::rc::{Retained, autoreleasepool};
use objc2_game_controller::{
    GCController, GCControllerButtonInput, GCControllerDirectionPad, GCExtendedGamepad,
};
use std::time::{Duration, Instant};

const SEARCH_PAUSE: Duration = Duration::from_millis(250);

struct Pad {
    controller: Retained<GCController>,
    buttons: Vec<(Button, Retained<GCControllerButtonInput>)>,
    sticks: [Retained<GCControllerDirectionPad>; 2],
    triggers: [Retained<GCControllerButtonInput>; 2],
}

#[derive(Default)]
pub(crate) struct Pads {
    slots: [Option<Pad>; GAMEPADS],
    next_search: Option<Instant>,
}

impl Pad {
    fn new(controller: Retained<GCController>) -> Option<Self> {
        let pad = unsafe { controller.extendedGamepad() }?;
        Some(Self {
            controller,
            buttons: buttons(&pad),
            sticks: unsafe { [pad.leftThumbstick(), pad.rightThumbstick()] },
            triggers: unsafe { [pad.leftTrigger(), pad.rightTrigger()] },
        })
    }

    fn read(&self) -> GamepadState {
        let stick = |pad: &GCControllerDirectionPad| unsafe { [pad.xAxis().value(), pad.yAxis().value()] };
        let [left, right] = &self.sticks;
        let mut state = GamepadState {
            left: stick(left),
            right: stick(right),
            triggers: self.triggers.each_ref().map(|trigger| unsafe { trigger.value() }),
            ..GamepadState::default()
        };
        for (button, input) in &self.buttons {
            state.set(*button, unsafe { input.isPressed() });
        }
        state
    }
}

fn buttons(pad: &GCExtendedGamepad) -> Vec<(Button, Retained<GCControllerButtonInput>)> {
    let cross = unsafe { pad.dpad() };
    let known = unsafe {
        [
            (Button::South, Some(pad.buttonA())),
            (Button::East, Some(pad.buttonB())),
            (Button::West, Some(pad.buttonX())),
            (Button::North, Some(pad.buttonY())),
            (Button::LeftShoulder, Some(pad.leftShoulder())),
            (Button::RightShoulder, Some(pad.rightShoulder())),
            (Button::Select, pad.buttonOptions()),
            (Button::Start, Some(pad.buttonMenu())),
            (Button::Guide, pad.buttonHome()),
            (Button::LeftStick, pad.leftThumbstickButton()),
            (Button::RightStick, pad.rightThumbstickButton()),
            (Button::PadUp, Some(cross.up())),
            (Button::PadDown, Some(cross.down())),
            (Button::PadLeft, Some(cross.left())),
            (Button::PadRight, Some(cross.right())),
        ]
    };
    known
        .into_iter()
        .filter_map(|(button, input)| Some((button, input?)))
        .collect()
}

impl Pads {
    fn search(&mut self) {
        let found = unsafe { GCController::controllers() };
        for slot in &mut self.slots {
            let gone = |pad: &mut Pad| !found.iter().any(|controller| controller == pad.controller);
            slot.take_if(gone);
        }
        for controller in &found {
            let known = |slot: &Option<Pad>| slot.as_ref().is_some_and(|pad| pad.controller == controller);
            if self.slots.iter().any(known) {
                continue;
            }
            if let Some(slot) = self.slots.iter_mut().find(|slot| slot.is_none()) {
                *slot = Pad::new(controller);
            }
        }
    }

    pub(crate) fn poll(&mut self) -> [Option<GamepadState>; GAMEPADS] {
        autoreleasepool(|_| {
            let now = Instant::now();
            if self.next_search.is_none_or(|next| now >= next) {
                self.search();
                self.next_search = Some(now + SEARCH_PAUSE);
            }
            self.slots.each_ref().map(|slot| slot.as_ref().map(Pad::read))
        })
    }

    pub(crate) fn rumble(&mut self, _slot: usize, _wanted: Rumble) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_controller_becomes_a_state() {
        let controller = unsafe { GCController::controllerWithExtendedGamepad() };
        let pad = Pad::new(controller).expect("extended gamepad");
        assert_eq!(pad.read(), GamepadState::default());
        let inputs = unsafe { pad.controller.extendedGamepad() }.expect("extended gamepad");
        unsafe {
            inputs.leftThumbstick().setValueForXAxis_yAxis(-0.5, 1.0);
            inputs.rightTrigger().setValue(0.75);
            inputs.buttonX().setValue(1.0);
            inputs.dpad().setValueForXAxis_yAxis(0.0, -1.0);
        }
        let state = pad.read();
        assert_eq!((state.left, state.right), ([-0.5, 1.0], [0.0; 2]));
        assert_eq!(state.triggers, [0.0, 0.75]);
        let expected = GamepadState::default().with(Button::West).with(Button::PadDown);
        assert_eq!(state.buttons, expected.buttons);
    }

    #[test]
    fn searching_twice_keeps_the_slots() {
        let mut pads = Pads::default();
        pads.search();
        let count = pads.slots.iter().flatten().count();
        pads.search();
        assert_eq!(pads.slots.iter().flatten().count(), count);
        assert_eq!(pads.poll().iter().flatten().count(), count);
    }
}
