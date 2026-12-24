use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
use std::collections::HashMap;
use thrust_core::{Error, Result};

pub(crate) const SIDE: usize = 1024;
pub(crate) const SOLID: [u16; 4] = [1, 1, 0, 0];
const RESERVED: usize = 3;
const MOST: usize = 4096;

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(crate) struct Glyph {
    pub source: [u16; 4],
    pub offset: [f32; 2],
    pub advance: f32,
}

pub(crate) struct Glyphs {
    font: FontVec,
    known: HashMap<(char, u16), Glyph>,
    pixels: Vec<u8>,
    pen: [usize; 2],
    row: usize,
    full: bool,
}

impl Glyphs {
    pub fn new(font: Vec<u8>) -> Result<Self> {
        Ok(Self {
            font: FontVec::try_from_vec(font).map_err(Error::wrap("raster.font", "read font"))?,
            known: HashMap::with_capacity(512),
            pixels: Vec::new(),
            pen: [RESERVED, 0],
            row: RESERVED,
            full: false,
        })
    }

    pub fn full(&self) -> bool {
        self.full
    }

    pub fn empty(&mut self) {
        self.known.clear();
        self.pen = [RESERVED, 0];
        self.row = RESERVED;
        self.full = false;
    }

    fn reserve(&mut self, [width, height]: [usize; 2]) -> Option<[usize; 2]> {
        let [mut x, mut y] = self.pen;
        let mut row = self.row;
        if x + width > SIDE {
            (x, y, row) = (0, y + row, 0);
        }
        if width > SIDE || y + height > SIDE {
            return None;
        }
        self.pen = [x + width, y];
        self.row = row.max(height);
        Some([x, y])
    }

    pub fn get(
        &mut self,
        letter: char,
        size: u16,
        write: impl FnOnce([usize; 4], &[u8]) -> Result<()>,
    ) -> Result<Glyph> {
        if let Some(glyph) = self.known.get(&(letter, size)) {
            return Ok(*glyph);
        }
        let scale = PxScale::from(f32::from(size));
        let scaled = self.font.as_scaled(scale);
        let id = self.font.glyph_id(letter);
        let mut glyph = Glyph {
            advance: scaled.h_advance(id),
            ..Glyph::default()
        };
        let baseline = scaled.ascent().round();
        let Some(outline) = self.font.outline_glyph(id.with_scale(scale)) else {
            self.keep(letter, size, glyph);
            return Ok(glyph);
        };
        let bounds = outline.px_bounds();
        let [width, height] = [bounds.width() as usize, bounds.height() as usize];
        let Some([x, y]) = self.reserve([width + 1, height + 1]) else {
            self.full = true;
            return Ok(glyph);
        };
        self.pixels.clear();
        self.pixels.resize(width * height, 0);
        outline.draw(|column, line, amount| {
            if let Some(pixel) = self.pixels.get_mut(line as usize * width + column as usize) {
                *pixel = (amount * 255.0 + 0.5) as u8;
            }
        });
        write([x, y, width, height], &self.pixels)?;
        glyph.source = [x, y, width, height].map(|value| value as u16);
        glyph.offset = [bounds.min.x, bounds.min.y + baseline];
        self.keep(letter, size, glyph);
        Ok(glyph)
    }

    fn keep(&mut self, letter: char, size: u16, glyph: Glyph) {
        if self.known.len() < MOST {
            self.known.insert((letter, size), glyph);
        } else {
            self.full = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glyphs() -> Option<Glyphs> {
        let font = thrust_platform::system_font();
        if font.is_none() {
            println!("skipped, no system font");
        }
        font.map(|font| Glyphs::new(font).expect("font"))
    }

    #[test]
    fn letters_are_drawn_once_and_do_not_overlap() {
        let Some(mut glyphs) = glyphs() else { return };
        let mut used = vec![false; SIDE * SIDE];
        for size in [13, 17] {
            for letter in ('!'..'~').chain('А'..'я') {
                let mut drawn = false;
                glyphs
                    .get(letter, size, |[x, y, width, height], pixels| {
                        assert_eq!(pixels.len(), width * height);
                        assert!(pixels.iter().any(|pixel| *pixel > 0), "{letter}");
                        for row in y..y + height {
                            for place in &mut used[row * SIDE + x..row * SIDE + x + width] {
                                assert!(!*place, "{letter}");
                                *place = true;
                            }
                        }
                        drawn = true;
                        Ok(())
                    })
                    .expect("letter");
                assert!(drawn);
                glyphs
                    .get(letter, size, |_, _| panic!("drawn twice"))
                    .expect("letter");
            }
        }
        assert!(!used[SIDE + 1], "the solid texel is free");
        assert!(!glyphs.full());
    }

    #[test]
    fn a_full_texture_is_reported_and_can_be_emptied() {
        let Some(mut glyphs) = glyphs() else { return };
        for size in 100..300 {
            glyphs.get('W', size, |_, _| Ok(())).expect("letter");
            glyphs.get('M', size, |_, _| Ok(())).expect("letter");
        }
        assert!(glyphs.full());
        glyphs.empty();
        assert!(glyphs.get('W', 100, |_, _| Ok(())).expect("letter").source[2] > 0);
        assert!(!glyphs.full());
    }

    #[test]
    fn a_broken_font_is_an_error() {
        assert!(Glyphs::new(vec![1, 2, 3]).is_err());
    }
}
