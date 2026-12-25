use super::{Button, GAMEPADS, GamepadState};
use gilrs::{Axis, GamepadId, Gilrs, MappingSource};

const SONY: u16 = 0x054c;
const NINTENDO: u16 = 0x057e;

const BUTTONS: [(gilrs::Button, Button); 17] = [
    (gilrs::Button::South, Button::South),
    (gilrs::Button::East, Button::East),
    (gilrs::Button::West, Button::West),
    (gilrs::Button::North, Button::North),
    (gilrs::Button::LeftTrigger, Button::LeftShoulder),
    (gilrs::Button::RightTrigger, Button::RightShoulder),
    (gilrs::Button::LeftTrigger2, Button::LeftTrigger),
    (gilrs::Button::RightTrigger2, Button::RightTrigger),
    (gilrs::Button::Select, Button::Select),
    (gilrs::Button::Start, Button::Start),
    (gilrs::Button::Mode, Button::Guide),
    (gilrs::Button::LeftThumb, Button::LeftStick),
    (gilrs::Button::RightThumb, Button::RightStick),
    (gilrs::Button::DPadUp, Button::PadUp),
    (gilrs::Button::DPadDown, Button::PadDown),
    (gilrs::Button::DPadLeft, Button::PadLeft),
    (gilrs::Button::DPadRight, Button::PadRight),
];

pub(crate) struct ForeignPads {
    source: Option<Gilrs>,
    slots: [Option<GamepadId>; GAMEPADS],
}

impl Default for ForeignPads {
    fn default() -> Self {
        Self {
            source: Gilrs::new().ok(),
            slots: [None; GAMEPADS],
        }
    }
}

impl ForeignPads {
    pub(crate) fn fill(&mut self, states: &mut [Option<GamepadState>; GAMEPADS]) {
        let Some(source) = &mut self.source else { return };
        while source.next_event().is_some() {}
        for (slot, state) in self.slots.iter_mut().zip(states.iter()) {
            *slot = slot.filter(|id| state.is_none() && source.connected_gamepad(*id).is_some());
        }
        for (id, pad) in source.gamepads() {
            if self.slots.contains(&Some(id)) || !foreign(&pad) {
                continue;
            }
            place(&mut self.slots, states, id);
        }
        for (slot, state) in self.slots.iter().zip(states) {
            if let Some(pad) = slot.and_then(|id| source.connected_gamepad(id)) {
                *state = Some(translate(&pad));
            }
        }
    }
}

fn place<T, S>(slots: &mut [Option<T>], taken: &[Option<S>], id: T) {
    let free = slots
        .iter_mut()
        .zip(taken)
        .find(|(slot, state)| slot.is_none() && state.is_none());
    if let Some((slot, _)) = free {
        *slot = Some(id);
    }
}

fn foreign(pad: &gilrs::Gamepad) -> bool {
    let seen_by_xinput = pad.uuid() == [0; 16] && !matches!(pad.vendor_id(), Some(SONY | NINTENDO));
    !seen_by_xinput && pad.mapping_source() != MappingSource::None
}

fn translate(pad: &gilrs::Gamepad) -> GamepadState {
    let trigger = |button| pad.button_data(button).map_or(0.0, |data| data.value());
    let mut state = GamepadState {
        left: [pad.value(Axis::LeftStickX), pad.value(Axis::LeftStickY)],
        right: [pad.value(Axis::RightStickX), pad.value(Axis::RightStickY)],
        triggers: [gilrs::Button::LeftTrigger2, gilrs::Button::RightTrigger2].map(trigger),
        ..GamepadState::default()
    };
    for (button, target) in BUTTONS {
        state.set(target, pad.is_pressed(button));
    }
    state
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pad_takes_the_first_slot_no_other_pad_has() {
        let mut slots = [None, Some(7), None, None];
        let taken = [Some(()), None, None, None];
        place(&mut slots, &taken, 8);
        place(&mut slots, &taken, 9);
        place(&mut slots, &taken, 10);
        assert_eq!(slots, [None, Some(7), Some(8), Some(9)]);
    }
}
