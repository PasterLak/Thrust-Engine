use crate::look::{faded, mix};
use crate::ui::{Touch, Ui};
use crate::{Color, Rect};
use std::fmt::Write;
use std::ops::RangeInclusive;

#[derive(Clone, Debug, PartialEq)]
pub struct Slide<'a> {
    pub range: RangeInclusive<f32>,
    pub step: f32,
    pub shown: f32,
    pub unit: &'a str,
}

impl Default for Slide<'_> {
    fn default() -> Self {
        Self {
            range: 0.0..=1.0,
            step: 0.05,
            shown: 100.0,
            unit: " %",
        }
    }
}

impl Ui<'_> {
    pub(crate) fn letters(&self) -> f32 {
        self.look.px(self.look.letters)
    }

    pub(crate) fn text_color(&self) -> Color {
        let paint = &self.look.paint;
        if self.enabled {
            paint.text
        } else {
            faded(paint.faint, 0.6)
        }
    }

    pub(crate) fn body(&mut self, id: u64, place: Rect, touch: Touch) -> f32 {
        let lit = touch.hovered || touch.focused;
        let glow = self.memory.glow(id, lit, self.input.delta);
        let paint = &self.look.paint;
        let color = mix(paint.widget, paint.lit, glow);
        let color = if self.enabled { color } else { faded(color, 0.5) };
        let border = if touch.focused { 2.0 } else { 0.0 };
        self.frame(place, color, paint.accent, border);
        glow
    }

    pub(crate) fn inside(&self, [left, top, width, height]: Rect) -> Rect {
        let pad = self.look.px(self.look.gap * 1.5);
        [left + pad, top, (width - pad * 2.0).max(0.0), height]
    }

    pub fn title(&mut self, text: &str) {
        let place = self.space(self.look.title * 1.4);
        let size = self.look.px(self.look.title);
        self.write(text, place, 0.0, size, self.look.paint.text);
    }

    pub fn label(&mut self, text: &str) {
        let place = self.space(self.look.letters * 1.4);
        self.write(text, place, 0.0, self.letters(), self.look.paint.faint);
    }

    pub fn text(&mut self, text: &str) {
        let size = self.letters();
        let space = self.pen.width(" ", size);
        for paragraph in text.split('\n') {
            let (mut start, mut end, mut width) = (0, 0, 0.0);
            for word in paragraph.split_inclusive(' ') {
                let own = self.pen.width(word.trim_end(), size);
                if width > 0.0 && width + own > self.width() {
                    self.line_of_text(&paragraph[start..end], size);
                    (start, width) = (end, 0.0);
                }
                end += word.len();
                width += own + space;
            }
            self.line_of_text(&paragraph[start..end], size);
        }
        self.gap(self.look.gap);
    }

    fn line_of_text(&mut self, text: &str, size: f32) {
        let place = self.space(self.look.letters * 1.4);
        self.gap(-self.look.gap);
        self.write(text.trim_end(), place, 0.0, size, self.look.paint.text);
    }

    pub fn line(&mut self) {
        let place = self.space(1.0);
        self.tile(place, 0.0, self.look.paint.edge);
    }

    pub fn button(&mut self, text: &str) -> bool {
        let place = self.space(self.look.row);
        let id = self.id(text);
        let touch = self.touch(id, place, false);
        self.body(id, place, touch);
        self.write(text, self.inside(place), 0.5, self.letters(), self.text_color());
        touch.clicked
    }

    pub fn entry(&mut self, text: &str, value: &str) -> bool {
        let place = self.space(self.look.row);
        let id = self.id(text);
        let touch = self.touch(id, place, false);
        self.body(id, place, touch);
        let [left, top, width, height] = self.inside(place);
        let half = width * 0.5;
        self.write(
            text,
            [left, top, half, height],
            0.0,
            self.letters(),
            self.text_color(),
        );
        let side = [left + half, top, half, height];
        self.write(value, side, 1.0, self.letters(), self.look.paint.faint);
        touch.clicked
    }

    pub fn toggle(&mut self, text: &str, value: &mut bool) -> bool {
        let place = self.space(self.look.row);
        let id = self.id(text);
        let touch = self.touch(id, place, false);
        *value ^= touch.clicked;
        self.body(id, place, touch);
        let [left, top, width, height] = self.inside(place);
        let [across, high] = [self.look.px(40.0), self.look.px(22.0)];
        let on = self
            .memory
            .glow(crate::memory::mark(id, "on"), *value, self.input.delta);
        let paint = &self.look.paint;
        let track = [
            left + width - across,
            (top + (height - high) * 0.5).round(),
            across,
            high,
        ];
        self.tile(track, high * 0.5, mix(paint.panel, paint.accent, on));
        let knob = self.look.px(16.0);
        let rim = (high - knob) * 0.5;
        let x = track[0] + rim + (across - knob - rim * 2.0) * on;
        self.tile([x, track[1] + rim, knob, knob], knob * 0.5, paint.text);
        let room = (width - across - self.look.px(self.look.gap)).max(0.0);
        self.write(
            text,
            [left, top, room, height],
            0.0,
            self.letters(),
            self.text_color(),
        );
        touch.clicked
    }

    pub fn slider(&mut self, text: &str, value: &mut f32, slide: &Slide<'_>) -> bool {
        let place = self.space(self.look.row);
        let id = self.id(text);
        let touch = self.touch(id, place, true);
        self.body(id, place, touch);
        let [left, top, width, height] = self.inside(place);
        let (name, number) = (width * 0.4, self.look.px(64.0));
        let gap = self.look.px(self.look.gap);
        let track = [left + name, top, (width - name - number - gap).max(1.0), height];
        let (low, high) = (*slide.range.start(), *slide.range.end());
        let before = *value;
        if touch.held
            && let Some([x, _]) = self.input.pointer
        {
            *value = low + (high - low) * ((x - track[0]) / track[2]).clamp(0.0, 1.0);
        }
        if touch.focused {
            *value += self.input.step[0] as f32 * slide.step;
        }
        if slide.step > 0.0 && *value != before {
            *value = low + ((*value - low) / slide.step).round() * slide.step;
        }
        *value = value.clamp(low, high);
        let part = if high > low {
            (*value - low) / (high - low)
        } else {
            0.0
        };
        let paint = &self.look.paint;
        let thick = self.look.px(6.0);
        let middle = (top + (height - thick) * 0.5).round();
        self.tile([track[0], middle, track[2], thick], thick * 0.5, paint.panel);
        let done = track[2] * part;
        let accent = if self.enabled { paint.accent } else { paint.faint };
        self.tile([track[0], middle, done, thick], thick * 0.5, accent);
        let knob = self.look.px(16.0);
        let knob_place = [
            track[0] + done - knob * 0.5,
            (top + (height - knob) * 0.5).round(),
            knob,
            knob,
        ];
        self.tile(knob_place, knob * 0.5, paint.text);
        self.write(
            text,
            [left, top, name - gap, height],
            0.0,
            self.letters(),
            self.text_color(),
        );
        let decimals = usize::from((slide.step * slide.shown).fract().abs() > 1e-4) * 2;
        let mut shown = std::mem::take(&mut self.memory.number);
        shown.clear();
        let _ = write!(shown, "{:.*}{}", decimals, *value * slide.shown, slide.unit);
        let side = [left + width - number, top, number, height];
        self.write(&shown, side, 1.0, self.letters(), paint.faint);
        self.memory.number = shown;
        *value != before
    }

    pub fn choice(&mut self, text: &str, value: &mut usize, names: &[&str]) -> bool {
        let place = self.space(self.look.row);
        let id = self.id(text);
        let touch = self.touch(id, place, true);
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
            names.get(*value).unwrap_or(&""),
            middle,
            0.5,
            self.letters(),
            color,
        );
        *value != before
    }

    pub fn tabs(&mut self, value: &mut usize, names: &[&str]) -> bool {
        let place = self.space(self.look.row);
        let gap = self.look.px(self.look.gap * 0.5);
        let count = names.len().max(1) as f32;
        let width = (place[2] - gap * (count - 1.0)) / count;
        let before = *value;
        for (index, name) in names.iter().enumerate() {
            let left = place[0] + (width + gap) * index as f32;
            let own = [left.round(), place[1], width.round(), place[3]];
            let id = self.id((name, "tab"));
            let touch = self.touch(id, own, false);
            if touch.clicked {
                *value = index;
            }
            self.body(id, own, touch);
            let chosen = *value == index;
            let paint = &self.look.paint;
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

    pub fn progress(&mut self, text: &str, part: f32) {
        let place = self.space(self.look.row * 0.7);
        let paint = &self.look.paint;
        let radius = self.look.px(self.look.radius * 0.6);
        self.tile(place, radius, paint.widget);
        let done = [place[0], place[1], place[2] * part.clamp(0.0, 1.0), place[3]];
        self.tile(done, radius.min(done[2] * 0.5), paint.accent);
        self.write(text, self.inside(place), 0.5, self.letters() * 0.85, paint.text);
    }
}
