use crate::layout::turning;
use crate::names::{BUTTONS, KEYS};
use crate::{Button, Gamepad, Input, Key};
use std::fmt::Write;
use thrust_core::{Error, Result};

const SLOTS: usize = 2;
const ANALOG_PRESS: f32 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Action {
    pub name: &'static str,
    pub group: u8,
    pub keys: [Option<Key>; SLOTS],
    pub buttons: [Option<Button>; SLOTS],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Key(usize),
    Button(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Waiting,
    Bound { taken_from: Option<usize> },
    Cancelled,
}

#[derive(Clone, Copy, Default)]
struct State {
    value: f32,
    pressed: bool,
    released: bool,
    seconds: f32,
}

pub struct Actions {
    first: Vec<Action>,
    list: Vec<Action>,
    states: Vec<State>,
    asked: Option<(usize, Slot)>,
    answer: Option<Answer>,
    muted: bool,
}

impl Action {
    pub const fn new(name: &'static str) -> Self {
        Self {
            name,
            group: 0,
            keys: [None; SLOTS],
            buttons: [None; SLOTS],
        }
    }

    #[must_use]
    pub const fn group(mut self, group: u8) -> Self {
        self.group = group;
        self
    }

    #[must_use]
    pub const fn key(mut self, key: Key) -> Self {
        let slot = if self.keys[0].is_some() { 1 } else { 0 };
        self.keys[slot] = Some(key);
        self
    }

    #[must_use]
    pub const fn button(mut self, button: Button) -> Self {
        let slot = if self.buttons[0].is_some() { 1 } else { 0 };
        self.buttons[slot] = Some(button);
        self
    }
}

fn depth(pad: &Gamepad, button: Button) -> f32 {
    let [x, y] = pad.left();
    let depth = match button {
        Button::LeftTrigger => pad.triggers()[0],
        Button::RightTrigger => pad.triggers()[1],
        Button::TiltUp => y,
        Button::TiltDown => -y,
        Button::TiltLeft => -x,
        Button::TiltRight => x,
        _ => f32::from(u8::from(pad.held(button))),
    };
    depth.clamp(0.0, 1.0)
}

fn release<T: PartialEq>(slots: &mut [Option<T>], wanted: &T) -> bool {
    let mut found = false;
    for slot in slots {
        if slot.as_ref() == Some(wanted) {
            *slot = None;
            found = true;
        }
    }
    found
}

impl Actions {
    pub fn new(list: &[Action]) -> Self {
        Self {
            first: list.to_vec(),
            list: list.to_vec(),
            states: vec![State::default(); list.len()],
            asked: None,
            answer: None,
            muted: false,
        }
    }

    pub fn list(&self) -> &[Action] {
        &self.list
    }

    pub fn update(&mut self, input: &Input, delta: f32) {
        self.answer = None;
        let pad = input.any_gamepad();
        if self.asked.is_some() {
            self.listen(input, &pad);
        }
        let mut busy = false;
        for (action, state) in self.list.iter().zip(&mut self.states) {
            let keys = action.keys.iter().flatten();
            let buttons = action.buttons.iter().flatten();
            let struck = keys.clone().any(|key| input.pressed(*key))
                || buttons.clone().any(|button| pad.pressed(*button));
            let pushed = keys.clone().any(|key| input.held(*key));
            let mut value = f32::from(u8::from(pushed));
            for button in buttons {
                value = value.max(depth(&pad, *button));
            }
            busy |= value > 0.0;
            if self.muted || self.asked.is_some() {
                (value, state.pressed) = (0.0, false);
            } else {
                state.pressed = struck;
            }
            let held = value >= ANALOG_PRESS;
            state.released = state.value >= ANALOG_PRESS && !held;
            state.seconds = if held {
                state.seconds + delta
            } else if state.released {
                state.seconds
            } else {
                0.0
            };
            state.value = value;
        }
        self.muted &= busy;
    }

    fn state(&self, action: usize) -> State {
        self.states.get(action).copied().unwrap_or_default()
    }

    pub fn held(&self, action: usize) -> bool {
        self.state(action).value >= ANALOG_PRESS
    }

    pub fn pressed(&self, action: usize) -> bool {
        self.state(action).pressed
    }

    pub fn released(&self, action: usize) -> bool {
        self.state(action).released
    }

    pub fn seconds(&self, action: usize) -> f32 {
        self.state(action).seconds
    }

    pub fn value(&self, action: usize) -> f32 {
        self.state(action).value
    }

    pub fn plane(&self, [left, right, down, up]: [usize; 4]) -> [f32; 2] {
        let x = self.value(right) - self.value(left);
        let y = self.value(up) - self.value(down);
        let length = x.hypot(y).max(1.0);
        [x / length, y / length]
    }

    pub fn look(input: &Input, delta: f32) -> [f32; 2] {
        let [x, y] = turning(&input.any_gamepad(), delta);
        [input.look[0] + x, input.look[1] + y]
    }

    pub fn ask(&mut self, action: usize, slot: Slot) {
        let (Slot::Key(place) | Slot::Button(place)) = slot;
        if action < self.list.len() && place < SLOTS {
            self.asked = Some((action, slot));
        }
    }

    pub fn asked(&self) -> Option<(usize, Slot)> {
        self.asked
    }

    pub fn answer(&self) -> Option<Answer> {
        self.answer.or(self.asked.map(|_| Answer::Waiting))
    }

    fn listen(&mut self, input: &Input, pad: &Gamepad) {
        let Some((action, slot)) = self.asked else {
            return;
        };
        if input.pressed(Key::Escape) || pad.pressed(Button::Start) {
            self.finish(Answer::Cancelled);
            return;
        }
        match slot {
            Slot::Key(place) => {
                if let Some((key, _)) = KEYS.iter().find(|(key, _)| input.pressed(*key)) {
                    let taken_from = self.bind_key(action, place, Some(*key));
                    self.finish(Answer::Bound { taken_from });
                }
            }
            Slot::Button(place) => {
                if let Some((button, _)) = BUTTONS.iter().find(|(button, _)| pad.pressed(*button)) {
                    let taken_from = self.bind_button(action, place, Some(*button));
                    self.finish(Answer::Bound { taken_from });
                }
            }
        }
    }

    fn finish(&mut self, answer: Answer) {
        (self.asked, self.answer, self.muted) = (None, Some(answer), true);
    }

    fn rivals(&mut self, action: usize) -> impl Iterator<Item = (usize, &mut Action)> {
        let group = self.list[action].group;
        let all = self.list.iter_mut().enumerate();
        all.filter(move |(_, other)| other.group == group || other.group == 0 || group == 0)
    }

    pub fn bind_key(&mut self, action: usize, place: usize, key: Option<Key>) -> Option<usize> {
        let mut taken = None;
        if let Some(key) = key {
            for (index, other) in self.rivals(action) {
                if release(&mut other.keys, &key) && index != action {
                    taken = Some(index);
                }
            }
        }
        self.list[action].keys[place] = key;
        taken
    }

    pub fn bind_button(&mut self, action: usize, place: usize, button: Option<Button>) -> Option<usize> {
        let mut taken = None;
        if let Some(button) = button {
            for (index, other) in self.rivals(action) {
                if release(&mut other.buttons, &button) && index != action {
                    taken = Some(index);
                }
            }
        }
        self.list[action].buttons[place] = button;
        taken
    }

    pub fn reset(&mut self) {
        self.list.clone_from(&self.first);
    }

    pub fn save(&self) -> String {
        let mut text = String::new();
        for action in &self.list {
            let keys = action.keys.map(|key| key.map_or("none", Key::name));
            let buttons = action.buttons.map(|button| button.map_or("none", Button::name));
            let _ = writeln!(
                text,
                "{}\t{}\t{}\t{}\t{}",
                action.name, keys[0], keys[1], buttons[0], buttons[1]
            );
        }
        text
    }

    pub fn load(&mut self, text: &str) -> Result<()> {
        let mut list = self.first.clone();
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            let broken = || Error::new("platform.actions", format!("not a binding: {line}"));
            let mut parts = line.split('\t');
            let name = parts.next().unwrap_or_default();
            let Some(action) = list.iter_mut().find(|action| action.name == name) else {
                continue;
            };
            let mut words = [""; SLOTS * 2];
            for word in &mut words {
                *word = parts.next().ok_or_else(broken)?;
            }
            for (slot, word) in action.keys.iter_mut().zip(&words[..SLOTS]) {
                *slot = (*word != "none")
                    .then(|| Key::from_name(word).ok_or_else(broken))
                    .transpose()?;
            }
            for (slot, word) in action.buttons.iter_mut().zip(&words[SLOTS..]) {
                *slot = (*word != "none")
                    .then(|| Button::from_name(word).ok_or_else(broken))
                    .transpose()?;
            }
        }
        self.list = list;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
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
        assert_eq!(actions.list()[FIRE].keys, [None, Some(Key::RightControl)]);
        input.end_frame();
        actions.update(&input, 0.1);
        assert!(!actions.held(JUMP) && actions.answer().is_none());
        input.set(Key::Click, false);
        actions.update(&input, 0.1);
        input.set(Key::Click, true);
        actions.update(&input, 0.1);
        assert!(actions.pressed(JUMP) && !actions.held(FIRE));
        assert_eq!(actions.bind_key(HONK, 0, Some(Key::Click)), None);
        actions.ask(HONK, Slot::Button(1));
        input.set(Key::Escape, true);
        actions.update(&input, 0.1);
        assert_eq!(actions.answer(), Some(Answer::Cancelled));
        actions.reset();
        assert_eq!(actions.list()[JUMP].keys[0], Some(Key::Up));
    }

    #[test]
    fn bindings_are_kept_as_text() {
        let (mut before, mut after) = (actions(), actions());
        before.bind_key(JUMP, 1, Some(Key::Semicolon));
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
}
