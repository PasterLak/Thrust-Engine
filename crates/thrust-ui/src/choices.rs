use crate::Color;
use crate::Rect;
use crate::memory::mark;
use crate::ui::{Role, Ui};
use crate::widgets::{Slide, Tone};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Menu<'a> {
    pub name: &'a str,
    pub items: &'a [&'a str],
}

impl Ui<'_> {
    pub fn choice(&mut self, text: &str, value: &mut usize, names: &[impl AsRef<str>]) -> bool {
        let place = self.space(self.look.row);
        let id = self.id(text);
        let touch = self.sense(id, place, true);
        self.note(Role::Choice, text, place, false, 0.0);
        self.body(id, place, touch);
        let [left, top, width, height] = self.inside(place);
        let name = width * 0.4;
        let area = [left + name, top, width - name, height];
        let back = self
            .input
            .pointer
            .is_some_and(|[x, _]| touch.clicked && !touch.focused && x < area[0] + area[2] * 0.4);
        let step = if touch.focused && self.input.step[0] != 0 {
            self.input.step[0] as isize
        } else if back {
            -1
        } else {
            isize::from(touch.clicked)
        };
        let count = names.len().max(1);
        let before = *value;
        *value = (*value % count).wrapping_add_signed(step + count as isize) % count;
        let color = self.text_color();
        self.write(text, [left, top, name, height], 0.0, self.letters(), color);
        let accent = if self.enabled {
            self.look.paint.accent
        } else {
            color
        };
        self.write("<", area, 0.0, self.letters(), accent);
        self.write(">", area, 1.0, self.letters(), accent);
        let arrow = self.look.px(self.look.letters);
        let middle = [area[0] + arrow, top, (area[2] - arrow * 2.0).max(0.0), height];
        self.write(
            names.get(*value).map_or("", AsRef::as_ref),
            middle,
            0.5,
            self.letters(),
            color,
        );
        *value != before
    }

    pub fn tabs(&mut self, value: &mut usize, names: &[impl AsRef<str>]) -> bool {
        let place = self.space(self.look.row);
        let gap = self.look.px(self.look.gap * 0.5);
        let count = names.len().max(1) as f32;
        let width = (place[2] - gap * (count - 1.0)) / count;
        let before = *value;
        for (index, name) in names.iter().map(AsRef::as_ref).enumerate() {
            let left = place[0] + (width + gap) * index as f32;
            let own = [left.round(), place[1], width.round(), place[3]];
            let id = self.id((name, "tab"));
            let touch = self.touch(id, own);
            if touch.clicked {
                *value = index;
            }
            self.note(Role::Tab, name, own, false, 0.0);
            self.body(id, own, touch);
            let chosen = *value == index;
            let paint = self.look.paint;
            let color = if chosen { paint.text } else { paint.faint };
            self.write(name, self.inside(own), 0.5, self.letters(), color);
            if chosen {
                let thick = self.look.px(3.0);
                let under = [own[0], own[1] + own[3] - thick, own[2], thick];
                self.tile(under, thick * 0.5, paint.accent);
            }
        }
        *value != before
    }

    pub fn pick(&mut self, text: &str, value: &mut usize, names: &[impl AsRef<str>]) -> bool {
        let place = self.space(self.look.row);
        let id = self.id(text);
        let touch = self.sense(id, place, true);
        self.note(Role::Choice, text, place, false, 0.0);
        self.body(id, place, touch);
        let before = *value;
        if touch.focused && self.input.step[0] != 0 && !names.is_empty() {
            let next = value.saturating_add_signed(self.input.step[0] as isize);
            *value = next.min(names.len() - 1);
        }
        let [left, top, width, height] = self.inside(place);
        let name = width * 0.4;
        if touch.clicked {
            let near = [left + name, place[1], width - name, place[3]];
            self.offer(id, near, names, Some(*value));
        }
        if let Some(index) = self.picked(id) {
            *value = index;
        }
        let (letters, color) = (self.letters(), self.text_color());
        self.write(text, [left, top, name, height], 0.0, letters, color);
        let shown = names.get(*value).map_or("", AsRef::as_ref);
        let area = [left + name, top, (width - name - letters * 1.5).max(0.0), height];
        self.write(shown, area, 0.0, letters, color);
        let sign = [left + width - letters, top, letters, height];
        self.arrow(sign, false);
        *value != before
    }

    pub(crate) fn arrow(&mut self, [left, top, width, height]: Rect, up: bool) {
        let step = self.look.px(1.0);
        let middle = [left + width * 0.5, top + height * 0.5];
        for row in 0..5 {
            let half = if up { row + 1 } else { 5 - row } as f32 * step;
            let line = middle[1] + (row as f32 - 2.5) * step;
            let place = [middle[0] - half, line, half * 2.0, step];
            self.tile(place, 0.0, self.look.paint.faint);
        }
    }

    pub fn menu_button(&mut self, text: &str, items: &[impl AsRef<str>]) -> Option<usize> {
        let place = self.space(self.look.row);
        let id = self.id(text);
        let touch = self.touch(id, place);
        self.note(Role::Button, text, place, false, 0.0);
        self.body(id, place, touch);
        self.write(text, self.inside(place), 0.5, self.letters(), self.text_color());
        if touch.clicked {
            self.offer(id, place, items, None);
        }
        self.picked(id)
    }

    pub fn menu_bar(&mut self, menus: &[Menu<'_>]) -> Option<[usize; 2]> {
        let area = self.space(self.look.row);
        let mut left = area[0];
        let mut taken = None;
        for (index, menu) in menus.iter().enumerate() {
            let size = self.letters();
            let wide = self.text_width(menu.name, size).ceil() + self.look.px(self.look.gap * 1.5) * 2.0;
            let wide = wide.max(area[3]);
            let place = [left, area[1], wide.min(area[0] + area[2] - left), area[3]];
            let id = self.id((menu.name, "menu"));
            let touch = self.touch(id, place);
            self.note(Role::Button, menu.name, place, false, 0.0);
            self.toned(id, place, touch, Tone::Bare);
            self.write(menu.name, self.inside(place), 0.5, size, self.text_color());
            if touch.clicked {
                self.offer(id, place, menu.items, None);
            }
            taken = self.picked(id).map(|item| [index, item]).or(taken);
            left += wide;
        }
        taken
    }

    pub fn menu(&mut self, items: &[impl AsRef<str>]) -> Option<usize> {
        let (last, place) = self.last?;
        let id = mark(last, "menu");
        if self.memory.second
            && self.enabled
            && self.is_over(place)
            && let Some([x, y]) = self.input.pointer
        {
            self.offer(id, [x, y, 0.0, 0.0], items, None);
        }
        self.picked(id)
    }

    pub fn color(&mut self, text: &str, value: &mut Color) -> bool {
        let before = *value;
        let row = [
            self.flow.left,
            self.flow.y,
            self.flow.width,
            self.look.px(self.look.row),
        ];
        self.fold(text, |ui| {
            let slide = Slide {
                range: 0.0..=255.0,
                step: 1.0,
                shown: 1.0,
                unit: "",
            };
            for (channel, name) in value.iter_mut().zip(["R", "G", "B", "A"]) {
                let mut part = f32::from(*channel);
                if ui.key((text, name)).slider(name, &mut part, &slide) {
                    *channel = part as u8;
                }
            }
        });
        let [left, top, width, height] = self.inside(row);
        let side = self.look.px(self.look.letters * 1.3);
        let swatch = [
            left + width - side * 2.0,
            top + (height - side) * 0.5,
            side * 2.0,
            side,
        ];
        self.boxed(swatch, *value, self.look.paint.edge, 1.0);
        *value != before
    }
}
