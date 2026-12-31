#![allow(dead_code)]

use thrust_ui::{Color, Edit, Look, Memory, Pen, Picture, Rect, Tile, Ui, UiInput};

pub const SIZE: [f32; 2] = [1280.0, 1080.0];

#[derive(Default)]
pub struct Notes {
    pub texts: Vec<(String, [f32; 2])>,
    pub tiles: Vec<Tile>,
    pub pictures: Vec<Picture>,
    pub widths: usize,
}

impl Pen for Notes {
    fn width(&mut self, text: &str, size: f32) -> f32 {
        self.widths += 1;
        text.chars().count() as f32 * size * 0.5
    }

    fn tile(&mut self, tile: &Tile) {
        self.tiles.push(*tile);
    }

    fn text(&mut self, text: &str, start: [f32; 2], _size: f32, _color: Color) {
        self.texts.push((text.to_owned(), start));
    }

    fn clip(&mut self, _area: Option<Rect>) {}

    fn picture(&mut self, picture: &Picture) {
        self.pictures.push(*picture);
    }
}

pub struct Stage {
    pub memory: Memory,
    pub notes: Notes,
    pub input: UiInput,
    pub look: Look,
}

impl Stage {
    pub fn new() -> Self {
        let mut memory = Memory::default();
        memory.watch(true);
        Self {
            memory,
            notes: Notes::default(),
            input: UiInput {
                delta: 0.02,
                ..UiInput::default()
            },
            look: Look::default(),
        }
    }

    pub fn run(&mut self, frames: usize, show: &mut dyn FnMut(&mut Ui<'_>)) {
        for _ in 0..frames {
            self.notes = Notes::default();
            self.memory
                .frame(&mut self.notes, &self.look, &self.input, SIZE, |ui| show(ui));
            self.input = UiInput {
                pointer: self.input.pointer,
                down: self.input.down,
                finger: self.input.finger,
                second: self.input.second,
                delta: self.input.delta,
                ..UiInput::default()
            };
        }
    }

    pub fn shows(&self, text: &str) -> bool {
        self.notes.texts.iter().any(|(shown, _)| shown == text)
    }

    pub fn place(&self, text: &str) -> [f32; 2] {
        let found = self.notes.texts.iter().rev().find(|(shown, _)| shown == text);
        let Some((_, [x, y])) = found else {
            panic!("{text} is not shown in {:?}", self.notes.texts);
        };
        [x + 4.0, y - 4.0]
    }

    pub fn widget(&self, name: &str) -> Rect {
        match self.memory.find(name) {
            Some(seen) => seen.place,
            None => panic!("{name} is not in {:?}", self.memory.seen()),
        }
    }

    pub fn point(&mut self, at: [f32; 2], show: &mut dyn FnMut(&mut Ui<'_>)) {
        self.input.pointer = Some(at);
        self.run(1, show);
    }

    pub fn press(&mut self, at: [f32; 2], show: &mut dyn FnMut(&mut Ui<'_>)) {
        self.point(at, show);
        self.input.down = true;
        self.run(1, show);
    }

    pub fn release(&mut self, show: &mut dyn FnMut(&mut Ui<'_>)) {
        self.input.down = false;
        self.run(1, show);
    }

    pub fn click(&mut self, at: [f32; 2], show: &mut dyn FnMut(&mut Ui<'_>)) {
        self.press(at, show);
        self.release(show);
    }

    pub fn click_on(&mut self, name: &str, show: &mut dyn FnMut(&mut Ui<'_>)) {
        let [left, top, width, height] = self.widget(name);
        self.click([left + width * 0.5, top + height * 0.5], show);
    }

    pub fn accept(&mut self, show: &mut dyn FnMut(&mut Ui<'_>)) {
        self.input.accept = true;
        self.run(1, show);
    }

    pub fn back(&mut self, show: &mut dyn FnMut(&mut Ui<'_>)) {
        self.input.back = true;
        self.run(1, show);
    }

    pub fn step(&mut self, step: [i32; 2], show: &mut dyn FnMut(&mut Ui<'_>)) {
        self.input.step = step;
        self.run(1, show);
    }

    pub fn write(&mut self, text: &str, show: &mut dyn FnMut(&mut Ui<'_>)) {
        self.input.edits.extend(text.chars().map(Edit::Write));
        self.run(1, show);
    }

    pub fn edit(&mut self, edit: Edit, show: &mut dyn FnMut(&mut Ui<'_>)) {
        self.input.edits.push(edit);
        self.run(1, show);
    }
}
