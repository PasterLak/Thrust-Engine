mod choices;
mod fields;
mod input;
mod layout;
mod look;
mod memory;
mod panels;
mod pictures;
mod popups;
mod proof;
mod texts;
mod tree;
mod ui;
mod walk;
mod widgets;
mod writing;

pub use fields::Number;
pub use input::{Edit, Step, UiInput};
pub use layout::Part;
pub use look::{Look, Nine, Paint, Screen, Skin};
pub use memory::Memory;
pub use panels::{Panel, Place};
pub use pictures::Slot;
pub use proof::{Fault, Flaw, Ruler, SCREENS, prove};
pub use thrust_text::Align;
pub use tree::{Event, Kind, Node, NodeId, Tree};
pub use ui::{Role, Seen, Touch, Ui};
pub use widgets::{Slide, Tone};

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PictureId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Picture {
    pub id: PictureId,
    pub place: Rect,
    pub source: Rect,
    pub tint: Color,
    pub radius: f32,
    pub crisp: bool,
}

impl Picture {
    pub fn new(id: PictureId, place: Rect) -> Self {
        Self {
            id,
            place,
            source: [0.0, 0.0, 1.0, 1.0],
            tint: [255; 4],
            radius: 0.0,
            crisp: false,
        }
    }
}

pub trait Pen {
    fn width(&mut self, text: &str, size: f32) -> f32;
    fn tile(&mut self, tile: &Tile);
    fn text(&mut self, text: &str, start: [f32; 2], size: f32, color: Color);
    fn clip(&mut self, area: Option<Rect>);
    fn picture(&mut self, _picture: &Picture) {}
}
