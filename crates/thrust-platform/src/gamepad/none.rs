use super::{GAMEPADS, GamepadState, Rumble};

#[derive(Default)]
pub(crate) struct Pads {}

impl Pads {
    pub(crate) fn poll(&mut self) -> [Option<GamepadState>; GAMEPADS] {
        [None; GAMEPADS]
    }

    pub(crate) fn rumble(&mut self, _slot: usize, _wanted: Rumble) {}
}
