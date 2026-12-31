use crate::memory::mark;
use crate::ui::{Role, Ui};
use crate::{Color, Place, Rect, Tone};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ask<'a> {
    pub title: &'a str,
    pub text: &'a str,
    pub yes: &'a str,
    pub no: &'a str,
    pub danger: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sign<'a> {
    Key(&'a str),
    Round(&'a str, Color),
}

#[cfg(feature = "window")]
const GREEN: Color = [96, 178, 80, 255];
#[cfg(feature = "window")]
const RED: Color = [214, 76, 70, 255];
#[cfg(feature = "window")]
const BLUE: Color = [70, 130, 214, 255];
#[cfg(feature = "window")]
const YELLOW: Color = [222, 178, 48, 255];

#[cfg(feature = "window")]
impl Sign<'static> {
    pub fn key(key: thrust_platform::Key) -> Self {
        Self::Key(key.name())
    }

    pub fn button(button: thrust_platform::Button) -> Self {
        use thrust_platform::Button;
        match button {
            Button::South => Self::Round("A", GREEN),
            Button::East => Self::Round("B", RED),
            Button::West => Self::Round("X", BLUE),
            Button::North => Self::Round("Y", YELLOW),
            Button::LeftShoulder => Self::Key("LB"),
            Button::RightShoulder => Self::Key("RB"),
            Button::LeftTrigger => Self::Key("LT"),
            Button::RightTrigger => Self::Key("RT"),
            Button::LeftStick => Self::Key("LS"),
            Button::RightStick => Self::Key("RS"),
            other => Self::Key(other.name()),
        }
    }

    pub fn of(input: &thrust_platform::Input, action: &thrust_platform::Action) -> Option<Self> {
        let key = action
            .keys
            .iter()
            .flatten()
            .next()
            .map(|combo| Self::key(combo.last));
        let mut buttons = action.buttons.iter().flatten();
        let button = buttons.next().map(|combo| Self::button(combo.last));
        if input.uses_gamepad() {
            button.or(key)
        } else {
            key.or(button)
        }
    }
}

impl Ui<'_> {
    pub fn ask(&mut self, ask: &Ask<'_>) -> Option<bool> {
        let mut answer = None;
        self.shade();
        let id = mark(0, (ask.title, "asked"));
        if *self.memory.cells.get(id, self.memory.frame) == 0.0 {
            *self.memory.cells.get(id, self.memory.frame) = 1.0;
            self.memory.wanted = Some(mark(mark(mark(0, (ask.title, "panel")), "answers"), "no"));
        }
        let parent = std::mem::replace(&mut self.flow.parent, 0);
        self.panel(ask.title, Place::Middle, 560.0, |ui| {
            ui.title(ask.title);
            if !ask.text.is_empty() {
                ui.text(ask.text);
            }
            ui.flow.parent = mark(ui.flow.parent, "answers");
            ui.row(&[1.0, 1.0], |ui, index| {
                if index == 0 {
                    let tone = if ask.danger { Tone::Danger } else { Tone::Accent };
                    if ui.key("yes").button_in(ask.yes, tone) {
                        answer = Some(true);
                    }
                } else {
                    let place = ui.space(ui.look.row);
                    let id = mark(ui.flow.parent, "no");
                    let touch = ui.touch(id, place);
                    ui.note(Role::Button, ask.no, place, false, 0.0);
                    ui.body(id, place, touch);
                    ui.write(ask.no, ui.inside(place), 0.5, ui.letters(), ui.text_color());
                    if touch.clicked {
                        answer = Some(false);
                    }
                }
            });
        });
        self.flow.parent = parent;
        if answer.is_none() && self.back() {
            answer = Some(false);
        }
        answer
    }

    pub(crate) fn sign_width(&mut self, sign: Sign<'_>, height: f32) -> f32 {
        match sign {
            Sign::Key(name) => (self.text_width(name, height * 0.6) + height * 0.6).max(height),
            Sign::Round(..) => height,
        }
    }

    pub(crate) fn draw_sign(&mut self, sign: Sign<'_>, place: Rect) {
        let paint = self.look.paint;
        let height = place[3];
        match sign {
            Sign::Key(name) => {
                self.boxed(place, paint.widget, paint.faint, 1.0);
                self.write(name, place, 0.5, height * 0.6, paint.text);
            }
            Sign::Round(name, color) => {
                self.tile(place, height * 0.5, color);
                self.write(name, place, 0.5, height * 0.65, [255; 4]);
            }
        }
    }

    pub fn hints(&mut self, hints: &[(Sign<'_>, &str)]) {
        let area = self.space(self.look.letters * 1.5);
        let gap = self.look.px(self.look.gap);
        let mut left = area[0];
        for (sign, text) in hints {
            let wide = self.sign_width(*sign, area[3]);
            self.draw_sign(*sign, [left, area[1], wide, area[3]]);
            left += wide + gap;
            let room = self.text_width(text, self.letters()).ceil();
            let rest = (area[0] + area[2] - left).max(0.0);
            let color = self.look.paint.text;
            self.write(
                text,
                [left, area[1], room.min(rest), area[3]],
                0.0,
                self.letters(),
                color,
            );
            left += room + gap * 2.0;
        }
        self.rests_at(area);
    }

    pub fn binding(&mut self, text: &str, signs: &[Sign<'_>], waiting: Option<&str>) -> bool {
        let place = self.space(self.look.row);
        let id = self.id(text);
        let touch = self.touch(id, place);
        self.note(Role::Button, text, place, false, 0.0);
        self.body(id, place, touch);
        let [left, top, width, height] = self.inside(place);
        let color = self.text_color();
        self.write(text, [left, top, width * 0.5, height], 0.0, self.letters(), color);
        let half = [left + width * 0.5, top, width * 0.5, height];
        if let Some(waiting) = waiting {
            self.memory.listens = true;
            self.memory.unsettle();
            let accent = self.look.paint.accent;
            self.write(waiting, half, 1.0, self.letters(), accent);
            return false;
        }
        let tall = self.look.px(self.look.row * 0.65);
        let mut right = left + width;
        for sign in signs.iter().rev() {
            let wide = self.sign_width(*sign, tall).min(right - half[0]);
            right -= wide;
            self.draw_sign(*sign, [right, top + ((height - tall) * 0.5).round(), wide, tall]);
            right -= self.look.px(self.look.gap * 0.5);
        }
        touch.clicked
    }

    #[cfg(feature = "window")]
    pub fn bind(
        &mut self,
        text: &str,
        actions: &mut thrust_platform::Actions,
        action: usize,
        slot: thrust_platform::Slot,
        waiting: &str,
    ) {
        use thrust_platform::Slot;
        let Some(now) = actions.list().get(action) else {
            return;
        };
        let mut signs = [Sign::Key(""); 3];
        let mut count = 0;
        let mut add = |sign| {
            signs[count] = sign;
            count += 1;
        };
        match slot {
            Slot::Key(place) => {
                let combo = now.keys.get(place).copied().flatten();
                let parts = combo.iter().flat_map(|combo| combo.parts());
                parts.for_each(|key| add(Sign::key(key)));
            }
            Slot::Button(place) => {
                let combo = now.buttons.get(place).copied().flatten();
                let parts = combo.iter().flat_map(|combo| combo.parts());
                parts.for_each(|button| add(Sign::button(button)));
            }
        }
        let asked = actions.asked() == Some((action, slot));
        if self.binding(text, &signs[..count], asked.then_some(waiting)) {
            self.memory.listens = true;
            actions.ask(action, slot);
        }
    }
}
