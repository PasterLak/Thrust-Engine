use crate::{Shape, Sheet, Style};
use thrust_gpu::ImageId;
use thrust_ui::{Color, Pen, Picture, PictureId, Rect, Tile};

pub fn picture_id(image: ImageId) -> PictureId {
    PictureId(image.slot())
}

fn style(size: f32, color: Color) -> Style {
    Style {
        size,
        color,
        ..Style::default()
    }
}

impl Pen for Sheet {
    fn width(&mut self, text: &str, size: f32) -> f32 {
        Sheet::width(self, text, &style(size, [0; 4]))
    }

    fn tile(&mut self, tile: &Tile) {
        self.shape(&Shape {
            place: tile.place,
            radius: tile.radius,
            border: tile.border,
            color: tile.color,
            edge: tile.edge,
            turn: 0.0,
        });
    }

    fn text(&mut self, text: &str, start: [f32; 2], size: f32, color: Color) {
        Sheet::text(self, text, start, &style(size, color));
    }

    fn clip(&mut self, area: Option<Rect>) {
        Sheet::clip(self, area);
    }

    fn picture(&mut self, picture: &Picture) {
        self.print(picture, 0.0);
    }
}
