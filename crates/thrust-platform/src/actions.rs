use crate::combos::{Combo, Part};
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
    pub keys: [Option<Combo<Key>>; SLOTS],
    pub buttons: [Option<Combo<Button>>; SLOTS],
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
struct Mark {
    down: bool,
    acts: bool,
}

#[derive(Clone, Copy, Default)]
struct State {
    keys: [Mark; SLOTS],
    buttons: [Mark; SLOTS],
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
    leads: (Option<Key>, Option<Button>),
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
    pub const fn key(self, key: Key) -> Self {
        self.keys(&[key])
    }

    #[must_use]
    pub const fn keys(mut self, together: &[Key]) -> Self {
        let slot = if self.keys[0].is_some() { 1 } else { 0 };
        self.keys[slot] = Some(Combo::new(together));
        self
    }

    #[must_use]
    pub const fn button(self, button: Button) -> Self {
        self.buttons(&[button])
    }

    #[must_use]
    pub const fn buttons(mut self, together: &[Button]) -> Self {
        let slot = if self.buttons[0].is_some() { 1 } else { 0 };
        self.buttons[slot] = Some(Combo::new(together));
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

fn release<T: Part>(slots: &mut [Option<Combo<T>>], wanted: &Combo<T>) -> bool {
    let mut found = false;
    for slot in slots {
        if slot.is_some_and(|own| own.is_like(wanted)) {
            *slot = None;
            found = true;
        }
    }
    found
}

fn are_rivals(one: u8, other: u8) -> bool {
    one == other || one == 0 || other == 0
}

fn is_beaten<T: Part>(
    combo: &Combo<T>,
    rivals: impl Iterator<Item = [Option<Combo<T>>; SLOTS]>,
    held: impl Fn(T) -> bool,
) -> bool {
    let longer =
        |other: &Combo<T>| other.last == combo.last && other.leads() > combo.leads() && other.is_ready(&held);
    rivals.flatten().flatten().any(|other| longer(&other))
}

fn choose<T: Part>(lead: &mut Option<T>, struck: Option<T>, held: impl Fn(T) -> bool) -> Option<Combo<T>> {
    match (struck, *lead) {
        (Some(part), _) if T::LEADS.contains(&part) => {
            *lead = Some(part);
            None
        }
        (Some(part), _) => Some(Combo::gathered(part, held)),
        (None, Some(part)) if !held(part) => Some(Combo::gathered(part, held)),
        _ => None,
    }
}

impl Mark {
    fn follow(
        &mut self,
        (value, struck): (f32, bool),
        ready: bool,
        beaten: impl FnOnce() -> bool,
    ) -> (f32, bool) {
        let down = value > 0.0;
        if struck || down && !self.down {
            self.acts = ready && !beaten();
        }
        self.down = down;
        let acts = self.acts && ready;
        self.acts = acts && down;
        (if acts { value } else { 0.0 }, struck && acts)
    }
}

impl Actions {
    pub fn new(list: &[Action]) -> Self {
        Self {
            first: list.to_vec(),
            list: list.to_vec(),
            states: vec![State::default(); list.len()],
            asked: None,
            leads: (None, None),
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
        let list = &self.list;
        for (action, state) in list.iter().zip(&mut self.states) {
            let rivals = || list.iter().filter(|other| are_rivals(action.group, other.group));
            let (mut value, mut struck) = (0_f32, false);
            for (mark, combo) in state.keys.iter_mut().zip(&action.keys) {
                let Some(combo) = combo else { continue };
                let key = combo.last;
                let now = (f32::from(u8::from(input.held(key))), input.pressed(key));
                busy |= now.0 > 0.0;
                let held = |key| input.held(key);
                let beaten = || is_beaten(combo, rivals().map(|other| other.keys), held);
                let (depth, begins) = mark.follow(now, combo.is_ready(held), beaten);
                (value, struck) = (value.max(depth), struck | begins);
            }
            for (mark, combo) in state.buttons.iter_mut().zip(&action.buttons) {
                let Some(combo) = combo else { continue };
                let now = (depth(&pad, combo.last), pad.pressed(combo.last));
                busy |= now.0 > 0.0;
                let held = |button| depth(&pad, button) >= ANALOG_PRESS;
                let beaten = || is_beaten(combo, rivals().map(|other| other.buttons), held);
                let (depth, begins) = mark.follow(now, combo.is_ready(held), beaten);
                (value, struck) = (value.max(depth), struck | begins);
            }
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
            (self.asked, self.leads) = (Some((action, slot)), (None, None));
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
                let struck = KEYS.iter().map(|(key, _)| *key).find(|key| input.pressed(*key));
                let chosen = choose(&mut self.leads.0, struck, |key| input.held(key));
                if let Some(combo) = chosen {
                    let taken_from = self.bind_key(action, place, Some(combo));
                    self.finish(Answer::Bound { taken_from });
                }
            }
            Slot::Button(place) => {
                let mut all = BUTTONS.iter().map(|(button, _)| *button);
                let struck = all.find(|button| pad.pressed(*button));
                let chosen = choose(&mut self.leads.1, struck, |button| {
                    depth(pad, button) >= ANALOG_PRESS
                });
                if let Some(combo) = chosen {
                    let taken_from = self.bind_button(action, place, Some(combo));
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
        all.filter(move |(_, other)| are_rivals(group, other.group))
    }

    pub fn bind_key(&mut self, action: usize, place: usize, key: Option<Combo<Key>>) -> Option<usize> {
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

    pub fn bind_button(
        &mut self,
        action: usize,
        place: usize,
        button: Option<Combo<Button>>,
    ) -> Option<usize> {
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
        let none = || "none".to_owned();
        for action in &self.list {
            let keys = action.keys.map(|own| own.map_or_else(none, |own| own.text()));
            let buttons = action.buttons.map(|own| own.map_or_else(none, |own| own.text()));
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
                    .then(|| Combo::from_text(word).ok_or_else(broken))
                    .transpose()?;
            }
            for (slot, word) in action.buttons.iter_mut().zip(&words[SLOTS..]) {
                *slot = (*word != "none")
                    .then(|| Combo::from_text(word).ok_or_else(broken))
                    .transpose()?;
            }
        }
        self.list = list;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
