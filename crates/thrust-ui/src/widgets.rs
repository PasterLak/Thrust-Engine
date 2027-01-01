use crate::contrast::brightness;
use crate::look::{faded, mix};
use crate::memory::mark;
use crate::ui::{Role, Touch, Ui, common};
use crate::{Color, Rect};
use std::fmt::Write;
use std::ops::RangeInclusive;
use thrust_text::{Align, reads_from_right};

const LINE: f32 = 1.4;

#[derive(Clone, Debug, PartialEq)]
pub struct Slide<'a> {
    pub range: RangeInclusive<f32>,
    pub step: f32,
    pub shown: f32,
    pub unit: &'a str,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Plain,
    Accent,
    Danger,
    Bare,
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

fn side(text: &str) -> f32 {
    Align::Start.share(reads_from_right(text))
}

const HALF_BRIGHT: f32 = 0.19;

pub(crate) fn ink(color: Color) -> Color {
    if brightness(color) > HALF_BRIGHT {
        [20, 22, 28, 255]
    } else {
        [248, 249, 252, 255]
    }
}

impl Ui<'_> {
    pub fn letters(&self) -> f32 {
        self.look.px(self.look.letters)
    }

    pub fn text_color(&self) -> Color {
        let paint = self.look.paint;
        if self.enabled {
            paint.text
        } else {
            faded(paint.faint, 0.6)
        }
    }

    pub fn body(&mut self, id: u64, place: Rect, touch: Touch) -> f32 {
        self.toned(id, place, touch, Tone::Plain)
    }

    pub(crate) fn toned(&mut self, id: u64, place: Rect, touch: Touch, tone: Tone) -> f32 {
        if self.is_hidden(place) {
            return 0.0;
        }
        let lit = touch.hovered || touch.focused;
        let glow = self.memory.glow(id, lit, self.input.delta);
        let paint = self.look.paint;
        let (accent, part) = (paint.accent, if self.enabled { 1.0 } else { 0.5 });
        let border = if touch.focused { 2.0 } else { 0.0 };
        if let (Some(nine), Tone::Plain) = (self.look.skin.widget, tone) {
            self.nine(&nine, place, part);
            if let Some(lit) = self.look.skin.lit.filter(|_| glow > 0.0) {
                self.nine(&lit, place, part * glow);
            }
            if border > 0.0 {
                self.boxed(place, [0; 4], accent, border);
            }
            return glow;
        }
        let color = match tone {
            Tone::Plain => mix(paint.widget, paint.lit, glow),
            Tone::Accent => mix(paint.accent, paint.text, glow * 0.2),
            Tone::Danger => mix(paint.danger, paint.text, glow * 0.2),
            Tone::Bare => faded(paint.lit, glow * 0.6),
        };
        let edge = if matches!(tone, Tone::Accent) {
            paint.text
        } else {
            accent
        };
        self.boxed(place, faded(color, part), edge, border);
        glow
    }

    pub fn inside(&self, [left, top, width, height]: Rect) -> Rect {
        let pad = self.look.px(self.look.gap * 1.5);
        [left + pad, top, (width - pad * 2.0).max(0.0), height]
    }

    pub fn title(&mut self, text: &str) {
        let place = self.space(self.look.title * 1.4);
        let size = self.look.px(self.look.title);
        self.write(text, place, side(text), size, self.look.paint.text);
        self.rests_at(place);
    }

    pub fn label(&mut self, text: &str) {
        let place = self.space(self.look.letters * 1.4);
        self.write(text, place, side(text), self.letters(), self.look.paint.faint);
        self.rests_at(place);
    }

    pub fn text(&mut self, text: &str) {
        self.paragraph(text, Align::Start, self.look.paint.text);
    }

    pub fn paragraph(&mut self, text: &str, align: Align, color: Color) {
        let (size, room, top) = (self.letters(), self.flow.width, self.flow.y);
        let step = self.look.px(self.look.letters * LINE);
        let clip = self.flow.clip;
        let frame = self.memory.frame;
        let rows = self.memory.texts.rows(self.pen, text, size, room, frame);
        let count = rows.len();
        let first = ((clip[1] - top) / step).floor().max(0.0) as usize;
        let last = ((clip[1] + clip[3] - top) / step).ceil().max(0.0) as usize;
        for index in first..last.min(count) {
            let rows = self.memory.texts.rows(self.pen, text, size, room, frame);
            let row = rows[index];
            let place = [self.flow.left, top + step * index as f32, room, step];
            let line = &text[row.start as usize..row.end as usize];
            self.write(line, place, align.share(row.from_right), size, color);
        }
        let tall = step * count as f32;
        self.rests_at([self.flow.left, top, room, tall]);
        self.flow.y = top + tall + self.look.px(self.look.gap);
    }

    pub fn line(&mut self) {
        let place = self.space(1.0);
        self.tile(place, 0.0, self.look.paint.edge);
    }

    pub fn button(&mut self, text: &str) -> bool {
        self.button_in(text, Tone::Plain)
    }

    pub fn button_in(&mut self, text: &str, tone: Tone) -> bool {
        let place = self.space(self.look.row);
        let id = self.id(text);
        let touch = self.touch(id, place);
        self.note(Role::Button, text, place, false, 0.0);
        self.toned(id, place, touch, tone);
        let paint = self.look.paint;
        let color = match tone {
            Tone::Accent if self.enabled => ink(paint.accent),
            Tone::Danger if self.enabled => ink(paint.danger),
            _ => self.text_color(),
        };
        self.write(text, self.inside(place), 0.5, self.letters(), color);
        touch.clicked
    }

    pub fn entry(&mut self, text: &str, value: &str) -> bool {
        let place = self.space(self.look.row);
        let id = self.id(text);
        let touch = self.touch(id, place);
        self.note(Role::Button, text, place, false, 0.0);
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
        let touch = self.touch(id, place);
        self.note(Role::Toggle, text, place, false, 0.0);
        *value ^= touch.clicked;
        self.body(id, place, touch);
        let [left, top, width, height] = self.inside(place);
        let [across, high] = [self.look.px(40.0), self.look.px(22.0)];
        let on = self.memory.glow(mark(id, "on"), *value, self.input.delta);
        let paint = self.look.paint;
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
        let touch = self.sense(id, place, true);
        self.note(Role::Slider, text, place, false, 0.0);
        self.body(id, place, touch);
        let [left, top, width, height] = self.inside(place);
        let (name, number) = (width * 0.4, self.look.px(64.0));
        let gap = self.look.px(self.look.gap);
        let track = [left + name, top, (width - name - number - gap).max(1.0), height];
        let (low, high) = (*slide.range.start(), *slide.range.end());
        let before = *value;
        let reach = track[0] - self.look.px(12.0);
        let begun = self.memory.grabbed_at[0] >= reach;
        let moves = if self.memory.may_swipe() {
            touch.clicked && !touch.focused
        } else {
            touch.held || self.input.finger && touch.clicked
        };
        if moves
            && begun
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
        *value = value.max(low).min(high);
        let part = if high > low {
            (*value - low) / (high - low)
        } else {
            0.0
        };
        let paint = self.look.paint;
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
        let mut shown = std::mem::take(&mut self.memory.writing.number);
        shown.clear();
        let _ = write!(shown, "{:.*}{}", decimals, *value * slide.shown, slide.unit);
        let side = [left + width - number, top, number, height];
        self.write(&shown, side, 1.0, self.letters(), paint.faint);
        self.memory.writing.number = shown;
        *value != before
    }

    pub fn progress(&mut self, text: &str, part: f32) {
        let place = self.space(self.look.row * 0.7);
        let paint = self.look.paint;
        let radius = self.look.px(self.look.radius * 0.6);
        self.tile(place, radius, paint.widget);
        let done = [place[0], place[1], place[2] * part.clamp(0.0, 1.0), place[3]];
        self.tile(done, radius.min(done[2] * 0.5), paint.accent);
        let (inside, letters) = (self.inside(place), self.letters() * 0.85);
        let rest = [done[0] + done[2], place[1], place[2] - done[2], place[3]];
        for (area, color) in [(done, ink(paint.accent)), (rest, paint.text)] {
            let clip = common(area, self.flow.clip);
            if clip[2] > 0.0 && clip[3] > 0.0 {
                self.pen.clip(Some(clip));
                self.write(text, inside, 0.5, letters, color);
            }
        }
        self.restore_clip();
        self.rests_at(place);
    }
}
