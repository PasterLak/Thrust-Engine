use ab_glyph::{Font, FontVec, GlyphId, PxScale, ScaleFont};
use thrust_core::{Error, QuickMap, Result};
use thrust_text::{Line, Setter, Sign, TAB_SPACES, is_hidden, is_simple};

pub(crate) const SIDE: usize = 1024;
pub(crate) const SOLID: [u16; 4] = [1, 1, 0, 0];
const RESERVED: usize = 3;
const MOST: usize = 4096;
const SHAPED: u32 = 1 << 31;
const DISC: u32 = 1 << 30;

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(crate) struct Glyph {
    pub source: [u16; 4],
    pub offset: [f32; 2],
    pub advance: f32,
}

pub(crate) struct Glyphs {
    fonts: Vec<FontVec>,
    setter: Setter,
    known: QuickMap<(u32, u16), Glyph>,
    pixels: Vec<u8>,
    pen: [usize; 2],
    row: usize,
    full: bool,
}

fn em(font: &FontVec) -> f32 {
    let units = font.units_per_em().unwrap_or_else(|| font.height_unscaled());
    units / font.height_unscaled()
}

fn read(font: Vec<u8>) -> Result<FontVec> {
    FontVec::try_from_vec(font).map_err(Error::wrap("raster.font", "read font"))
}

impl Glyphs {
    pub fn new(font: Vec<u8>) -> Result<Self> {
        Ok(Self {
            fonts: vec![read(font)?],
            setter: Setter::default(),
            known: QuickMap::with_capacity_and_hasher(512, Default::default()),
            pixels: Vec::new(),
            pen: [RESERVED, 0],
            row: RESERVED,
            full: false,
        })
    }

    pub fn add_font(&mut self, font: Vec<u8>) -> Result<()> {
        self.fonts.push(read(font)?);
        self.known.clear();
        self.full = true;
        Ok(())
    }

    pub fn line(&mut self, text: &str, from_right: Option<bool>) -> Option<Line> {
        if is_simple(text) && from_right != Some(true) {
            return None;
        }
        for font in &self.fonts[self.setter.fonts()..] {
            self.setter.add_font(font.as_slice()).ok()?;
        }
        self.setter.directed(0, text, from_right).ok()
    }

    pub fn sign(&self, index: usize) -> Sign {
        self.setter.sign(index)
    }

    pub fn until(&self, line: Line, end: usize) -> f32 {
        let signs = (line.first..line.first + line.count).map(|index| self.sign(index));
        let shown = signs.filter(|sign| (sign.letter as usize) < end);
        shown.map(|sign| sign.advance).sum()
    }

    pub fn line_height(&self, size: u16) -> f32 {
        let font = self.fonts[0].as_scaled(PxScale::from(f32::from(size)));
        (font.height() + font.line_gap()).ceil()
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
        let key = (u32::from(letter), size);
        if let Some(glyph) = self.known.get(&key) {
            return Ok(*glyph);
        }
        if is_hidden(letter) {
            let mut glyph = Glyph::default();
            if letter == '\t' {
                glyph.advance = self.get(' ', size, write)?.advance * TAB_SPACES;
            }
            return Ok(glyph);
        }
        let glyph = |font: &FontVec| font.glyph_id(letter);
        let font = self.fonts.iter().position(|font| glyph(font).0 > 0).unwrap_or(0);
        let grown = self.em() / em(&self.fonts[font]);
        self.draw(key, font, glyph(&self.fonts[font]), grown, write)
    }

    pub fn shaped(
        &mut self,
        sign: Sign,
        size: u16,
        write: impl FnOnce([usize; 4], &[u8]) -> Result<()>,
    ) -> Result<Glyph> {
        let key = (SHAPED | u32::from(sign.font) << 16 | u32::from(sign.glyph), size);
        if let Some(glyph) = self.known.get(&key) {
            return Ok(*glyph);
        }
        let font = usize::from(sign.font);
        let grown = self.em() / em(&self.fonts[font]);
        self.draw(key, font, GlyphId(sign.glyph), grown, write)
    }

    pub fn em(&self) -> f32 {
        em(&self.fonts[0])
    }

    pub fn ascent(&self, size: u16) -> f32 {
        let scaled = self.fonts[0].as_scaled(PxScale::from(f32::from(size)));
        scaled.ascent().round()
    }

    pub fn disc(
        &mut self,
        radius: u16,
        border: u16,
        write: impl FnOnce([usize; 4], &[u8]) -> Result<()>,
    ) -> Result<Glyph> {
        let key = (DISC | u32::from(border), radius);
        if let Some(glyph) = self.known.get(&key) {
            return Ok(*glyph);
        }
        let side = usize::from(radius) * 2;
        let Some([x, y]) = self.reserve([side + 1, side + 1]) else {
            self.full = true;
            return Ok(Glyph::default());
        };
        let outer = f32::from(radius);
        let inner = if border > 0 {
            outer - f32::from(border)
        } else {
            -1.0
        };
        self.pixels.clear();
        self.pixels.extend((0..side * side).map(|index| {
            let [across, down] = [index % side, index / side].map(|place| place as f32 + 0.5 - outer);
            let away = across.hypot(down);
            let cover = (outer - away + 0.5).clamp(0.0, 1.0) - (inner - away + 0.5).clamp(0.0, 1.0);
            (cover * 255.0 + 0.5) as u8
        }));
        write([x, y, side, side], &self.pixels)?;
        let glyph = Glyph {
            source: [x, y, side, side].map(|value| value as u16),
            ..Glyph::default()
        };
        self.keep(key, glyph);
        Ok(glyph)
    }

    fn draw(
        &mut self,
        key: (u32, u16),
        font: usize,
        id: GlyphId,
        grown: f32,
        write: impl FnOnce([usize; 4], &[u8]) -> Result<()>,
    ) -> Result<Glyph> {
        let size = key.1;
        let scale = PxScale::from(f32::from(size) * grown);
        let scaled = self.fonts[font].as_scaled(scale);
        let mut glyph = Glyph {
            advance: scaled.h_advance(id),
            ..Glyph::default()
        };
        let baseline = self.ascent(size);
        let Some(outline) = self.fonts[font].outline_glyph(id.with_scale(scale)) else {
            self.keep(key, glyph);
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
        self.keep(key, glyph);
        Ok(glyph)
    }

    fn keep(&mut self, key: (u32, u16), glyph: Glyph) {
        if self.known.len() < MOST {
            self.known.insert(key, glyph);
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
    fn joined_letters_are_as_large_as_their_places() {
        const ARABIC: &[u8] = include_bytes!("../../thrust-text/tests/fonts/arabic.ttf");
        let Some(mut glyphs) = glyphs() else { return };
        glyphs.add_font(ARABIC.to_vec()).expect("font");
        let line = glyphs.line("السلام", None).expect("line");
        for index in line.first..line.first + line.count {
            let sign = glyphs.sign(index);
            let drawn = glyphs.shaped(sign, 40, |_, _| Ok(())).expect("letter").advance;
            let wanted = sign.advance * glyphs.em() * 40.0;
            assert!((drawn - wanted).abs() < 0.01, "{drawn} {wanted}");
        }
    }

    #[test]
    fn control_characters_draw_nothing() {
        let Some(mut glyphs) = glyphs() else { return };
        let mut get = |letter| glyphs.get(letter, 16, |_, _| Ok(())).expect("letter");
        let space = get(' ').advance;
        assert_eq!(['\r', '\n', '\u{200b}'].map(&mut get), [Glyph::default(); 3]);
        assert_eq!(get('\t').advance, space * TAB_SPACES);
    }

    #[test]
    fn a_broken_font_is_an_error() {
        assert!(Glyphs::new(vec![1, 2, 3]).is_err());
    }
}
