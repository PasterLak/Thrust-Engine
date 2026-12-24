use super::{GAMEPADS, GamepadState};

#[derive(Default)]
pub(crate) struct Pads;

impl Pads {
    pub(crate) fn poll(&mut self) -> [Option<GamepadState>; GAMEPADS] {
        [None; GAMEPADS]
    }
}
