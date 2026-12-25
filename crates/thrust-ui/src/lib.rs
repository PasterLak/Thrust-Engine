mod fields;
mod input;
mod look;
mod memory;
mod ui;
mod widgets;

pub use input::{Edit, Step, UiInput};
pub use look::{Look, Paint};
pub use memory::Memory;
pub use ui::{Place, Ui};
pub use widgets::Slide;

pub type Rect = [f32; 4];
pub type Color = [u8; 4];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tile {
    pub place: Rect,
    pub radius: f32,
    pub border: f32,
    pub color: Color,
    pub edge: Color,
}

pub trait Pen {
    fn width(&mut self, text: &str, size: f32) -> f32;
    fn tile(&mut self, tile: &Tile);
    fn text(&mut self, text: &str, start: [f32; 2], size: f32, color: Color);
    fn clip(&mut self, area: Option<Rect>);
}
