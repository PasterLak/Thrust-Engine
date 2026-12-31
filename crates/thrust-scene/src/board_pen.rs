use crate::canvas::{Canvas, Picture};
use thrust_ui::{Color, Pen, Rect, Tile};

pub struct BoardPen<'a> {
    canvas: &'a mut Canvas,
    pictures: &'a [Picture],
}

impl<'a> BoardPen<'a> {
    pub fn new(canvas: &'a mut Canvas, pictures: &'a [Picture]) -> Self {
        canvas.limit(None);
        Self { canvas, pictures }
    }
}

impl Drop for BoardPen<'_> {
    fn drop(&mut self) {
        self.canvas.limit(None);
    }
}

impl Pen for BoardPen<'_> {
    fn width(&mut self, text: &str, size: f32) -> f32 {
        self.canvas.width(text, size)
    }

    fn tile(&mut self, tile: &Tile) {
        if tile.color[3] > 0 {
            self.canvas.round(tile.place, tile.radius, tile.color);
        }
        if tile.border > 0.0 {
            self.canvas.ring(tile.place, tile.radius, tile.border, tile.edge);
        }
    }

    fn text(&mut self, text: &str, start: [f32; 2], size: f32, color: Color) {
        self.canvas.text(text, start, size, color);
    }

    fn clip(&mut self, area: Option<Rect>) {
        self.canvas.limit(area);
    }

    fn picture(&mut self, picture: &thrust_ui::Picture) {
        if let Some(own) = self.pictures.get(picture.id.0 as usize) {
            let place = picture.place.map(|side| side.round() as i32);
            let opacity = f32::from(picture.tint[3]) / 255.0;
            self.canvas.picture(own, place, opacity);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use thrust_ui::{Look, Memory, Place, UiInput};

    #[test]
    fn a_ring_is_hollow_and_a_clip_cuts_both_ways() {
        let mut canvas = Canvas::blank([20, 20]);
        let mut pen = BoardPen::new(&mut canvas, &[]);
        let ring = Tile {
            place: [2.0, 2.0, 16.0, 16.0],
            radius: 0.0,
            border: 2.0,
            color: [0; 4],
            edge: [255; 4],
        };
        pen.clip(Some([0.0, 0.0, 10.0, 12.0]));
        pen.tile(&ring);
        drop(pen);
        let lit = |x: usize, y: usize| canvas.pixels()[y * 20 + x] != 0;
        assert!(lit(2, 2) && lit(3, 10) && lit(9, 3));
        assert!(!lit(10, 3) && !lit(3, 12) && !lit(5, 5));
    }

    #[test]
    fn a_menu_stands_on_a_board() {
        let Some(font) = thrust_platform::system_font() else {
            println!("skipped, no font");
            return;
        };
        let mut canvas = Canvas::new(&font, [400, 300]).unwrap();
        let mut memory = Memory::default();
        for _ in 0..3 {
            canvas.clear([0; 4]);
            let mut pen = BoardPen::new(&mut canvas, &[]);
            let input = UiInput::default();
            memory.frame(&mut pen, &Look::default(), &input, [400.0, 300.0], |ui| {
                ui.panel("menu", Place::Middle, 300.0, |ui| {
                    ui.button("Play");
                });
            });
        }
        let lit = canvas.pixels().iter().filter(|pixel| **pixel != 0).count();
        assert!(lit > 300 * 80 - 2000, "{lit}");
        assert_eq!(canvas.pixels()[0], 0);
    }
}
