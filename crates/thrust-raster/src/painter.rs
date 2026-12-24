use crate::glyphs::{Glyph, Glyphs, SIDE, SOLID};
use thrust_core::Result;
use thrust_core::bytemuck::{Pod, Zeroable};

const ELLIPSIS: char = '…';

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct Quad {
    pub place: [f32; 4],
    pub source: [u16; 4],
    pub color: [u16; 4],
}

pub trait Canvas: Sized {
    type Context;

    fn new(context: Self::Context, letters: usize, quads: usize) -> Result<Self>;
    fn write_letters(&self, place: [usize; 4], pixels: &[u8]) -> Result<()>;
    fn present(&mut self, size: [u32; 2], quads: &[Quad]) -> Result<()>;
    fn picture(&mut self, size: [u32; 2], quads: &[Quad]) -> Result<Vec<u8>>;
    fn describe(&self) -> String;
    fn problems(&self) -> u32;
}

pub struct Painter<C: Canvas> {
    canvas: C,
    glyphs: Glyphs,
    quads: Vec<Quad>,
    capacity: usize,
    lost: usize,
}

fn wide(color: [u8; 4]) -> [u16; 4] {
    color.map(|channel| u16::from(channel) * 257)
}

impl<C: Canvas> Painter<C> {
    pub fn new(context: C::Context, font: Vec<u8>, capacity: usize) -> Result<Self> {
        let glyphs = Glyphs::new(font)?;
        let canvas = C::new(context, SIDE, capacity)?;
        canvas.write_letters([0, 0, 2, 2], &[255; 4])?;
        Ok(Self {
            canvas,
            glyphs,
            quads: Vec::with_capacity(capacity),
            capacity,
            lost: 0,
        })
    }

    pub fn describe(&self) -> String {
        self.canvas.describe()
    }

    pub fn problems(&self) -> u32 {
        self.canvas.problems()
    }

    pub fn lost(&self) -> usize {
        self.lost
    }

    pub fn incomplete(&self) -> bool {
        self.glyphs.full()
    }

    pub fn begin(&mut self) {
        self.quads.clear();
        self.lost = 0;
        if self.glyphs.full() {
            self.glyphs.empty();
        }
    }

    fn push(&mut self, quad: Quad) {
        if self.quads.len() < self.capacity {
            self.quads.push(quad);
        } else {
            self.lost += 1;
        }
    }

    pub fn rect(&mut self, place: [f32; 4], color: [u8; 4]) {
        self.push(Quad {
            place,
            source: SOLID,
            color: wide(color),
        });
    }

    fn glyph(&mut self, letter: char, size: u16) -> Result<Glyph> {
        let canvas = &self.canvas;
        self.glyphs
            .get(letter, size, |place, pixels| canvas.write_letters(place, pixels))
    }

    pub fn width(&mut self, text: &str, size: u16) -> Result<f32> {
        let mut width = 0.0;
        for letter in text.chars() {
            width += self.glyph(letter, size)?.advance;
        }
        Ok(width)
    }

    fn cut(&mut self, text: &str, size: u16, limit: f32) -> Result<Option<usize>> {
        let ending = self.glyph(ELLIPSIS, size)?.advance;
        let (mut width, mut end) = (0.0, 0);
        for (index, letter) in text.char_indices() {
            if width + ending <= limit {
                end = index;
            }
            width += self.glyph(letter, size)?.advance;
            if width > limit {
                return Ok(Some(end));
            }
        }
        Ok(None)
    }

    pub fn text(
        &mut self,
        text: &str,
        [x, y]: [f32; 2],
        size: u16,
        color: [u8; 4],
        limit: f32,
    ) -> Result<f32> {
        let cut = self.cut(text, size, limit)?;
        let shown = &text[..cut.unwrap_or(text.len())];
        let mut pen = x;
        for letter in shown.chars().chain(cut.map(|_| ELLIPSIS)) {
            let glyph = self.glyph(letter, size)?;
            if pen + glyph.advance > x + limit {
                break;
            }
            if glyph.source[2] > 0 {
                let [left, top] = [pen.round() + glyph.offset[0], y.round() + glyph.offset[1]];
                let [width, height] = [glyph.source[2], glyph.source[3]].map(f32::from);
                self.push(Quad {
                    place: [left, top, width, height],
                    source: glyph.source,
                    color: wide(color),
                });
            }
            pen += glyph.advance;
        }
        Ok(pen - x)
    }

    pub fn present(&mut self, size: [u32; 2]) -> Result<()> {
        self.canvas.present(size, &self.quads)
    }

    pub fn picture(&mut self, size: [u32; 2]) -> Result<Vec<u8>> {
        self.canvas.picture(size, &self.quads)
    }
}
