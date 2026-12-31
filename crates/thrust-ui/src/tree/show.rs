use super::{Event, Kind, Node, NodeId, Tree, WIDGET};
use crate::{Number, Part, Slide, Slot, Touch, Ui};

const MOST_CELLS: usize = 16;

type Own<'a> = &'a mut dyn FnMut(&mut Ui<'_>, NodeId);

impl Tree {
    pub fn show(&mut self, ui: &mut Ui<'_>) {
        self.show_with(ui, |_, _| {});
    }

    pub fn show_with(&mut self, ui: &mut Ui<'_>, mut own: impl FnMut(&mut Ui<'_>, NodeId)) {
        self.events.clear();
        self.each(ui, self.root(), &mut own);
    }

    fn each(&mut self, ui: &mut Ui<'_>, id: NodeId, own: Own<'_>) {
        for index in 0..self.children(id).len() {
            self.draw(ui, self.children(id)[index], own);
        }
    }

    fn cells(&self, id: NodeId) -> ([NodeId; MOST_CELLS], [Part; MOST_CELLS], usize) {
        let (mut cells, mut parts) = ([id; MOST_CELLS], [Part::Share(1.0); MOST_CELLS]);
        let mut count = 0;
        for child in self.children(id) {
            let node = &self.held[child.index as usize].node;
            if node.shown && count < MOST_CELLS {
                (cells[count], parts[count]) = (*child, node.part);
                count += 1;
            }
        }
        (cells, parts, count)
    }

    fn next(&self, id: NodeId, from: usize) -> Option<(usize, NodeId)> {
        let mut children = self.children(id).iter().copied().enumerate().skip(from);
        children.find(|(_, child)| self.held[child.index as usize].node.shown)
    }

    fn count(&self, id: NodeId) -> usize {
        let shown = |child: &&NodeId| self.held[child.index as usize].node.shown;
        self.children(id).iter().filter(shown).count()
    }

    fn seen(&self, id: NodeId, wanted: usize) -> Option<NodeId> {
        let children = self.children(id).iter().copied();
        let mut shown = children.filter(|child| self.held[child.index as usize].node.shown);
        shown.nth(wanted)
    }

    fn draw(&mut self, ui: &mut Ui<'_>, id: NodeId, own: Own<'_>) {
        let slot = id.index as usize;
        if !self.held[slot].node.shown {
            return;
        }
        let mut node = std::mem::take(&mut self.held[slot].node);
        let (parent, look, enabled) = (ui.flow.parent, ui.look, ui.enabled);
        ui.flow.parent = id.mark();
        ui.enabled &= node.enabled;
        ui.look.paint = node.paint.unwrap_or(look.paint);
        let before = self.events.len();
        if !self.leaf(ui, id, &mut node, own) {
            self.branch(ui, id, &mut node, own);
        }
        if self.events.len() > before {
            ui.memory.unsettle();
        }
        (ui.flow.parent, ui.look, ui.enabled) = (parent, look, enabled);
        self.held[slot].node = node;
    }

    fn branch(&mut self, ui: &mut Ui<'_>, id: NodeId, node: &mut Node, own: Own<'_>) {
        match &mut node.kind {
            Kind::Row => {
                let (cells, parts, count) = self.cells(id);
                ui.columns(&parts[..count], |ui, index| self.draw(ui, cells[index], own));
            }
            Kind::Rows(height) => {
                let (cells, parts, count) = self.cells(id);
                ui.rows(*height, &parts[..count], |ui, index| {
                    self.draw(ui, cells[index], own)
                });
            }
            Kind::Grid(columns) => {
                let (shown, mut from) = (self.count(id), 0);
                ui.grid(shown, *columns, |ui, _| {
                    if let Some((place, child)) = self.next(id, from) {
                        from = place + 1;
                        self.draw(ui, child, own);
                    }
                });
            }
            Kind::Tiles(width) => {
                let (shown, mut from) = (self.count(id), 0);
                ui.tiles(shown, *width, |ui, _| {
                    if let Some((place, child)) = self.next(id, from) {
                        from = place + 1;
                        self.draw(ui, child, own);
                    }
                });
            }
            Kind::Aligned(width, align) => ui.aligned(*width, *align, |ui| self.each(ui, id, own)),
            Kind::Panel(panel) => ui.panel_with(&node.name, panel, |ui| self.each(ui, id, own)),
            Kind::Window(start, width) => {
                if ui.window(&node.name, *start, *width, |ui| self.each(ui, id, own)) {
                    node.shown = false;
                    self.events.push((id, Event::Closed));
                }
            }
            Kind::Sideways(height, width) => {
                ui.sideways(&node.name, *height, *width, |ui| self.each(ui, id, own));
            }
            Kind::Shade => {
                ui.shade();
                self.each(ui, id, own);
            }
            Kind::Scroll(height) => ui.scroll(&node.name, *height, |ui| self.each(ui, id, own)),
            Kind::Rest => {
                let height = ui.rest();
                ui.scroll(&node.name, height, |ui| self.each(ui, id, own));
            }
            Kind::Fold(text) => {
                ui.key(WIDGET).fold(text, |ui| self.each(ui, id, own));
            }
            Kind::Pages(page) => {
                if let Some(child) = self.seen(id, *page) {
                    self.draw(ui, child, own);
                }
            }
            _ => self.each(ui, id, own),
        }
    }

    fn leaf(&mut self, ui: &mut Ui<'_>, id: NodeId, node: &mut Node, own: Own<'_>) -> bool {
        let event = |happened: bool, event: Event| happened.then_some(event);
        let mut happened = None;
        match &mut node.kind {
            Kind::Title(text) => ui.title(text),
            Kind::Label(text) => ui.label(text),
            Kind::Text(text, align, color) => {
                let color = color.unwrap_or(ui.look.paint.text);
                ui.paragraph(text, *align, color);
            }
            Kind::Rich(text) => ui.rich(text),
            Kind::Line => ui.line(),
            Kind::Gap(height) => ui.gap(*height),
            Kind::Button(text, tone) => {
                happened = event(ui.key(WIDGET).button_in(text, *tone), Event::Pressed);
            }
            Kind::Entry(text, value) => {
                happened = event(ui.key(WIDGET).entry(text, value), Event::Pressed);
            }
            Kind::Toggle(text, on) => {
                happened = event(ui.key(WIDGET).toggle(text, on), Event::Changed);
            }
            Kind::Slider {
                text,
                value,
                range,
                step,
                shown,
                unit,
            } => {
                let slide = Slide {
                    range: range[0]..=range[1],
                    step: *step,
                    shown: *shown,
                    unit,
                };
                happened = event(ui.key(WIDGET).slider(text, value, &slide), Event::Changed);
            }
            Kind::Choice {
                text,
                value,
                names,
                list,
            } => {
                let ui = ui.key(WIDGET);
                let changed = if *list {
                    ui.pick(text, value, names)
                } else {
                    ui.choice(text, value, names)
                };
                happened = event(changed, Event::Changed);
            }
            Kind::Tabs(value, names) => happened = event(ui.tabs(value, names), Event::Changed),
            Kind::Field { text, value, most } => {
                happened = event(ui.key(WIDGET).field(text, value, *most), Event::Changed);
                if ui.accepted() {
                    self.events.push((id, Event::Accepted));
                }
            }
            Kind::Area { value, height, most } => {
                let changed = ui.key(WIDGET).area(&node.name, value, *height, *most);
                happened = event(changed, Event::Changed);
            }
            Kind::Number {
                text,
                value,
                range,
                step,
                decimals,
                unit,
            } => {
                let number = Number {
                    range: range[0]..=range[1],
                    step: *step,
                    decimals: *decimals,
                    unit,
                };
                happened = event(ui.key(WIDGET).number(text, value, &number), Event::Changed);
            }
            Kind::Progress(text, part) => ui.progress(text, *part),
            Kind::Picture(picture, size) => {
                ui.picture(*picture, *size);
            }
            Kind::Slot {
                picture,
                count,
                chosen,
                side,
                payload,
            } => {
                let slot = Slot {
                    picture: *picture,
                    count: *count,
                    label: "",
                    chosen: *chosen,
                    side: *side,
                    wait: 0.0,
                };
                let touch: Touch = ui.key(WIDGET).slot(&node.name, &slot);
                happened = event(touch.clicked, Event::Pressed);
                if let Some(dropped) = ui.dropped() {
                    self.events.push((id, Event::Dropped(dropped)));
                }
                if let Some(payload) = payload {
                    ui.drag(*payload, *picture);
                }
            }
            Kind::Own(height) => {
                let before = ui.flow.y;
                own(ui, id);
                ui.flow.y = ui.flow.y.max(before + ui.look.px(*height));
            }
            _ => return false,
        }
        if let Some(happened) = happened {
            self.events.push((id, happened));
        }
        if !node.hint.is_empty() {
            ui.tip(&node.hint);
        }
        true
    }
}
