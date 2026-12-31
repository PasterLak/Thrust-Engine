use crate::memory::mark;
use crate::panels::arrange;
use crate::ui::{Role, Ui};
use crate::{Place, Tile, Tone};
use thrust_text::Align;

const SHOWN: usize = 4;
const WAITING: usize = 16;
const SECONDS: f32 = 4.0;
const FADING: f32 = 0.25;
const WIDTH: f32 = 420.0;

struct Notice {
    text: String,
    tone: Tone,
    age: f32,
}

pub(crate) struct Notices {
    list: Vec<Notice>,
    pub place: Place,
}

impl Default for Notices {
    fn default() -> Self {
        Self {
            list: Vec::new(),
            place: Place::TopRight,
        }
    }
}

impl crate::Memory {
    pub fn say(&mut self, text: &str, tone: Tone) {
        let list = &mut self.notices.list;
        if let Some(last) = list.last_mut().filter(|last| last.text == text) {
            last.age = last.age.min(FADING);
            return;
        }
        if list.len() == WAITING {
            list.remove(0);
        }
        list.push(Notice {
            text: text.to_owned(),
            tone,
            age: 0.0,
        });
    }

    pub fn notices_at(&mut self, place: Place) {
        self.notices.place = place;
    }
}

impl Ui<'_> {
    pub fn say(&mut self, text: &str, tone: Tone) {
        self.memory.say(text, tone);
    }

    pub(crate) fn show_notices(&mut self) {
        if self.memory.notices.list.is_empty() {
            return;
        }
        let mut list = std::mem::take(&mut self.memory.notices.list);
        let place = self.memory.notices.place;
        self.pen.clip(None);
        let safe = self.look.safe(self.size);
        let (pad, gap) = (self.look.px(12.0), self.look.px(self.look.gap));
        let margin = self.look.px(self.look.margin);
        let width = self.look.px(WIDTH).min(safe[2] - margin * 2.0);
        let (size, step) = (self.letters(), self.look.px(self.look.letters * 1.4));
        let up = matches!(place, Place::BottomLeft | Place::Bottom | Place::BottomRight);
        let mut moved = 0.0;
        for (index, notice) in list.iter_mut().take(SHOWN).enumerate() {
            notice.age += self.input.delta;
            let part = (notice.age / FADING).min((SECONDS - notice.age) / FADING);
            let part = part.clamp(0.0, 1.0);
            let frame = self.memory.frame;
            let room = width - pad * 2.0;
            let count = self
                .memory
                .texts
                .rows(self.pen, &notice.text, size, room, frame)
                .len();
            let height = step * count as f32 + pad;
            let [left, top] = arrange(place, [width, height], safe, margin);
            let top = if up { top - moved } else { top + moved };
            moved += (height + gap) * part;
            let paint = self.look.paint;
            let edge = match notice.tone {
                Tone::Accent => paint.accent,
                Tone::Danger => paint.danger,
                _ => paint.edge,
            };
            let own = [left, top, width, height];
            self.last = Some((mark(0, (index, "notice")), own));
            self.faded(part, [0.0; 2], |ui| {
                ui.pen.tile(&Tile {
                    place: own,
                    radius: ui.look.px(ui.look.radius),
                    border: ui.look.px(1.0),
                    color: paint.panel,
                    edge,
                });
                ui.tile([left, top, ui.look.px(4.0), height], 0.0, edge);
                ui.note(Role::Other, &notice.text, own, false, 0.0);
                (ui.flow.left, ui.flow.width, ui.flow.y) = (left + pad, room, top + pad * 0.5);
                ui.paragraph(&notice.text, Align::Start, paint.text);
            });
        }
        list.retain(|notice| notice.age < SECONDS);
        self.memory.unsettle();
        list.append(&mut self.memory.notices.list);
        self.memory.notices.list = list;
    }
}
