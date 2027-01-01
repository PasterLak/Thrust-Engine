use crate::painter::{Canvas, Painter, Quad, whole, wide};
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
        let place = tile.place.map(whole);
        if tile.radius < 1.0 && tile.border < 0.5 {
            if tile.color[3] > 0 {
                self.solid(place, tile.color);
            }
            return Ok(());
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    struct Nowhere;

    impl Canvas for Nowhere {
        type Context = ();

        fn new((): (), _: usize, _: usize) -> Result<Self> {
            Ok(Self)
        }

        fn write_letters(&self, _: [usize; 4], _: &[u8]) -> Result<()> {
            Ok(())
        }

        fn open_pictures(&mut self, _: usize) -> Result<()> {
            Ok(())
        }

        fn write_picture(&self, _: [usize; 4], _: &[u8]) -> Result<()> {
            Ok(())
        }

        fn present(&mut self, _: [u32; 2], _: &[Quad]) -> Result<()> {
            Ok(())
        }

        fn picture(&mut self, _: [u32; 2], _: &[Quad]) -> Result<Vec<u8>> {
            Ok(Vec::new())
        }

        fn describe(&self) -> String {
            String::new()
        }

        fn problems(&self) -> u32 {
            0
        }
    }

    fn painter() -> Option<Painter<Nowhere>> {
        let Some(font) = thrust_platform::system_font() else {
            println!("skipped, no system font");
            return None;
        };
        Some(Painter::new((), font, 4096).expect("painter"))
    }

    fn tile(place: Rect, radius: f32, border: f32) -> Tile {
        let color = [90, 160, 240, 255];
        Tile {
            place,
            radius,
            border,
            color,
            edge: color,
        }
    }

    #[test]
    fn whole_numbers_are_those_of_round() {
        for step in -4000..4000 {
            let value = step as f32 * 0.25;
            assert_eq!(whole(value), value.round(), "{value}");
        }
    }

    #[test]
    fn a_tile_inside_its_area_is_not_cut() {
        let Some(mut painter) = painter() else { return };
        painter.begin();
        Painter::clip(&mut painter, Some([10.0, 10.0, 100.0, 100.0]));
        for place in [
            [10.0, 10.0, 100.0, 100.0],
            [0.0, 20.0, 30.0, 10.0],
            [200.0, 20.0, 5.0, 5.0],
        ] {
            painter.tile(&tile(place, 0.0, 0.0));
        }
        let (_, quads) = painter.drawn();
        let places: Vec<_> = quads.iter().map(|quad| quad.place).collect();
        assert_eq!(places, [[10.0, 10.0, 100.0, 100.0], [10.0, 20.0, 20.0, 10.0]]);
    }

    #[test]
    #[ignore = "benchmark"]
    fn bench_tiles() {
        let Some(mut painter) = painter() else { return };
        for (name, radius, border) in [("plain", 0.0, 0.0), ("round", 6.0, 1.0)] {
            thrust_counting::bench(&format!("raster/400 {name} tiles"), || {
                painter.begin();
                Painter::clip(&mut painter, Some([10.0, 10.0, 900.0, 900.0]));
                for index in 0..400_u16 {
                    let place = [f32::from(index) * 2.0 + 20.3, 30.7, 2.0, 21.4];
                    painter.tile(&tile(place, radius, border));
                }
            });
        }
    }
}
