use crate::painter::{Canvas, Painter, Quad, wide};
use thrust_core::Result;
use thrust_ui::{Color, Pen, Picture, Rect, Tile};

const MOST_DRAWN: u16 = 64;

impl<C: Canvas> Painter<C> {
    fn corners(
        &mut self,
        [left, top, width, height]: Rect,
        color: Color,
        [radius, border]: [u16; 2],
    ) -> Result<()> {
        let canvas = &self.canvas;
        let drawn = radius.min(MOST_DRAWN);
        let border = (f32::from(border) * f32::from(drawn) / f32::from(radius)).ceil() as u16;
        let disc = self
            .glyphs
            .disc(drawn, border, |place, pixels| canvas.write_letters(place, pixels))?;
        if disc.source[2] == 0 {
            return Ok(());
        }
        let side = f32::from(radius);
        for corner in 0..4_u16 {
            let [across, down] = [corner % 2, corner / 2];
            let [x, y] = [f32::from(across), f32::from(down)];
            self.push(Quad {
                place: [left + (width - side) * x, top + (height - side) * y, side, side],
                source: [
                    disc.source[0] + across * drawn,
                    disc.source[1] + down * drawn,
                    drawn,
                    drawn,
                ],
                color: wide(color),
            });
        }
        Ok(())
    }

    fn shape(&mut self, tile: &Tile) -> Result<()> {
        let place = tile.place.map(f32::round);
        let [left, top, width, height] = place;
        let most = (width.min(height) * 0.5).max(0.0);
        let radius = tile.radius.min(most).floor();
        let border = tile.border.round().clamp(0.0, (width.min(height) * 0.5).max(0.0));
        let inner = width - radius * 2.0;
        if tile.color[3] > 0 {
            if radius > 0.0 {
                self.corners(place, tile.color, [radius as u16, 0])?;
                self.solid([left + radius, top, inner, radius], tile.color);
                self.solid([left + radius, top + height - radius, inner, radius], tile.color);
            }
            self.solid([left, top + radius, width, height - radius * 2.0], tile.color);
        }
        if border > 0.0 {
            let start = radius.max(border);
            if radius > 0.0 {
                self.corners(place, tile.edge, [radius as u16, border.min(radius) as u16])?;
            }
            let [across, down] = [width - radius * 2.0, height - start * 2.0];
            self.solid([left + radius, top, across, border], tile.edge);
            self.solid([left + radius, top + height - border, across, border], tile.edge);
            self.solid([left, top + start, border, down], tile.edge);
            self.solid([left + width - border, top + start, border, down], tile.edge);
        }
        Ok(())
    }

    fn solid(&mut self, place: Rect, color: Color) {
        if place[2] > 0.0 && place[3] > 0.0 {
            self.rect(place, color);
        }
    }

    fn letters(&self, size: f32) -> u16 {
        (size / self.glyphs.em()).round() as u16
    }

    fn count<T: Default>(&mut self, result: Result<T>) -> T {
        self.lost += usize::from(result.is_err());
        result.unwrap_or_default()
    }
}

impl<C: Canvas> Pen for Painter<C> {
    fn width(&mut self, text: &str, size: f32) -> f32 {
        let width = Painter::width(self, text, self.letters(size));
        self.count(width)
    }

    fn tile(&mut self, tile: &Tile) {
        let drawn = self.shape(tile);
        self.count(drawn);
    }

    fn text(&mut self, text: &str, [left, baseline]: [f32; 2], size: f32, color: Color) {
        let size = self.letters(size);
        let top = baseline.round() - self.glyphs.ascent(size);
        let drawn = Painter::text(self, text, [left, top], size, color, f32::MAX);
        self.count(drawn);
    }

    fn clip(&mut self, area: Option<Rect>) {
        Painter::clip(self, area);
    }

    fn picture(&mut self, picture: &Picture) {
        match self.pictures.source(picture) {
            Some(source) => self.push(Quad {
                place: picture.place,
                source,
                color: wide(picture.tint),
            }),
            None => self.lost += 1,
        }
    }
}
