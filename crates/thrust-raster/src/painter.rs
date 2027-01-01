use crate::glyphs::{Glyph, Glyphs, SIDE, SOLID};
use crate::pictures::{ART_SIDE, Pictures};
use thrust_core::Result;
use thrust_core::bytemuck::{Pod, Zeroable};
use thrust_text::{Align, Line, next_line, reads_from_right};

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
    fn open_pictures(&mut self, side: usize) -> Result<()>;
    fn write_picture(&self, place: [usize; 4], pixels: &[u8]) -> Result<()>;
    fn present(&mut self, size: [u32; 2], quads: &[Quad]) -> Result<()>;
    fn picture(&mut self, size: [u32; 2], quads: &[Quad]) -> Result<Vec<u8>>;
    fn describe(&self) -> String;
    fn problems(&self) -> u32;
}

pub struct Painter<C: Canvas> {
    pub(crate) canvas: C,
    pub(crate) glyphs: Glyphs,
    pub(crate) pictures: Pictures,
    clip: Option<[f32; 4]>,
    quads: Vec<Quad>,
    capacity: usize,
    pub(crate) lost: usize,
}

pub(crate) fn whole(value: f32) -> f32 {
    (value + 0.5_f32.copysign(value)) as i32 as f32
}

fn cut(mut quad: Quad, area: [f32; 4]) -> Option<Quad> {
    let [left, top, width, height] = quad.place;
    let across = left >= area[0] && left + width <= area[0] + area[2];
    if across && top >= area[1] && top + height <= area[1] + area[3] && width > 0.0 && height > 0.0 {
        return Some(quad);
    }
    for axis in 0..2 {
        let (start, size) = (quad.place[axis], quad.place[axis + 2]);
        let before = (area[axis] - start).clamp(0.0, size);
        let after = (start + size - area[axis] - area[axis + 2]).clamp(0.0, size);
        let left = size - before - after;
        if left <= 0.0 {
            return None;
        }
        (quad.place[axis], quad.place[axis + 2]) = (start + before, left);
        if quad.source[axis + 2] > 0 {
            let fine = f32::from(quad.source[axis + 2]) / size;
            quad.source[axis] += (before * fine).round() as u16;
            quad.source[axis + 2] = (left * fine).round() as u16;
        }
    }
    Some(quad)
}

pub(crate) fn wide(color: [u8; 4]) -> [u16; 4] {
    color.map(|channel| u16::from(channel) * 257)
}

impl<C: Canvas> Painter<C> {
    pub fn new(context: C::Context, font: Vec<u8>, capacity: usize) -> Result<Self> {
        Self::on(C::new(context, SIDE, capacity)?, font, capacity)
    }

    pub(crate) fn on(canvas: C, font: Vec<u8>, capacity: usize) -> Result<Self> {
        let glyphs = Glyphs::new(font)?;
        canvas.write_letters([0, 0, 2, 2], &[255; 4])?;
        Ok(Self {
            canvas,
            glyphs,
            pictures: Pictures::default(),
            clip: None,
            quads: Vec::with_capacity(capacity),
            capacity,
            lost: 0,
        })
    }

    pub fn add_font(&mut self, font: Vec<u8>) -> Result<()> {
        self.glyphs.add_font(font)
    }

    pub fn add_picture(&mut self, size: [u32; 2], rgba: &[u8]) -> Result<thrust_ui::PictureId> {
        if self.pictures.is_empty() {
            self.canvas.open_pictures(ART_SIDE)?;
        }
        let canvas = &self.canvas;
        self.pictures
            .add(size, rgba, |place, pixels| canvas.write_picture(place, pixels))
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
        self.clip = None;
        if self.glyphs.full() {
            self.glyphs.empty();
        }
    }

    pub fn clip(&mut self, area: Option<[f32; 4]>) {
        self.clip = area.map(|area| area.map(f32::round));
    }

    pub(crate) fn push(&mut self, quad: Quad) {
        let Some(quad) = self.clip.map_or(Some(quad), |area| cut(quad, area)) else {
            return;
        };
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

    pub fn line_height(&self, size: u16) -> f32 {
        self.glyphs.line_height(size)
    }

    pub fn paragraph(
        &mut self,
        text: &str,
        place: [f32; 3],
        align: Align,
        size: u16,
        color: [u8; 4],
    ) -> Result<f32> {
        self.lines(text, place, size, Some((align, color)))
    }

    pub fn measure(&mut self, text: &str, width: f32, size: u16) -> Result<f32> {
        self.lines(text, [0.0, 0.0, width], size, None)
    }

    fn lines(
        &mut self,
        text: &str,
        [left, top, width]: [f32; 3],
        size: u16,
        look: Option<(Align, [u8; 4])>,
    ) -> Result<f32> {
        let step = self.line_height(size);
        let (mut down, mut result) = (0.0, Ok(()));
        for mut rest in text.split('\n') {
            let from_right = reads_from_right(rest);
            loop {
                let (shown, next) = next_line(rest, width, |part| {
                    let wide = self.reach(part, size, Some(from_right));
                    wide.unwrap_or_else(|error| {
                        result = Err(error);
                        0.0
                    })
                });
                std::mem::replace(&mut result, Ok(()))?;
                let line = &rest[..shown];
                if let Some((align, color)) = look {
                    let wide = self.reach(line, size, Some(from_right))?;
                    let start = left + (width - wide) * align.share(from_right);
                    let place = [start, top + down];
                    self.directed(line, place, size, color, f32::INFINITY, Some(from_right))?;
                }
                down += step;
                rest = &rest[next..];
                if rest.is_empty() {
                    break;
                }
            }
        }
        Ok(down)
    }

    pub fn width(&mut self, text: &str, size: u16) -> Result<f32> {
        self.reach(text, size, None)
    }

    fn reach(&mut self, text: &str, size: u16, from_right: Option<bool>) -> Result<f32> {
        if let Some(line) = self.glyphs.line(text, from_right) {
            return Ok(line.width * f32::from(size) * self.glyphs.em());
        }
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
        self.directed(text, [x, y], size, color, limit, None)
    }

    fn directed(
        &mut self,
        text: &str,
        [x, y]: [f32; 2],
        size: u16,
        color: [u8; 4],
        limit: f32,
        from_right: Option<bool>,
    ) -> Result<f32> {
        if let Some(line) = self.glyphs.line(text, from_right) {
            return self.shaped(text, line, [x, y], size, color, limit);
        }
        let cut = self.cut(text, size, limit)?;
        let shown = &text[..cut.unwrap_or(text.len())];
        let mut pen = x;
        for letter in shown.chars().chain(cut.map(|_| ELLIPSIS)) {
            let glyph = self.glyph(letter, size)?;
            if pen + glyph.advance > x + limit {
                break;
            }
            self.place(glyph, [pen, y], color);
            pen += glyph.advance;
        }
        Ok(pen - x)
    }

    fn place(&mut self, glyph: Glyph, [x, y]: [f32; 2], color: [u8; 4]) {
        if glyph.source[2] > 0 {
            let [left, top] = [whole(x) + glyph.offset[0], whole(y) + glyph.offset[1]];
            let [width, height] = [glyph.source[2], glyph.source[3]].map(f32::from);
            self.push(Quad {
                place: [left, top, width, height],
                source: glyph.source,
                color: wide(color),
            });
        }
    }

    fn shaped(
        &mut self,
        text: &str,
        whole: Line,
        [x, y]: [f32; 2],
        size: u16,
        color: [u8; 4],
        limit: f32,
    ) -> Result<f32> {
        let em = f32::from(size) * self.glyphs.em();
        let (mut line, mut start, mut ending) = (whole, x, None);
        if whole.width * em > limit {
            let dots = self.glyph(ELLIPSIS, size)?;
            let room = (limit - dots.advance) / em;
            if dots.advance > limit {
                return Ok(0.0);
            }
            let mut end = text.len();
            loop {
                let mut ends = text[..end].char_indices().rev().map(|(index, _)| index);
                end = ends
                    .find(|end| self.glyphs.until(whole, *end) <= room)
                    .unwrap_or(0);
                line = self
                    .glyphs
                    .line(&text[..end], Some(whole.from_right))
                    .unwrap_or_default();
                if end == 0 || line.width <= room {
                    break;
                }
            }
            if whole.from_right {
                start += dots.advance;
                ending = Some((dots, x));
            } else {
                ending = Some((dots, x + line.width * em));
            }
        }
        for index in line.first..line.first + line.count {
            let sign = self.glyphs.sign(index);
            let canvas = &self.canvas;
            let glyph = self
                .glyphs
                .shaped(sign, size, |place, pixels| canvas.write_letters(place, pixels))?;
            self.place(glyph, [start + sign.place[0] * em, y + sign.place[1] * em], color);
        }
        if let Some((dots, at)) = ending {
            self.place(dots, [at, y], color);
            return Ok(line.width * em + dots.advance);
        }
        Ok(line.width * em)
    }

    pub(crate) fn drawn(&mut self) -> (&mut C, &[Quad]) {
        (&mut self.canvas, &self.quads)
    }

    pub fn present(&mut self, size: [u32; 2]) -> Result<()> {
        self.canvas.present(size, &self.quads)
    }

    pub fn picture(&mut self, size: [u32; 2]) -> Result<Vec<u8>> {
        self.canvas.picture(size, &self.quads)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quad_is_cut_with_its_letter() {
        let quad = Quad {
            place: [10.0, 20.0, 8.0, 8.0],
            source: [100, 200, 8, 8],
            color: [0; 4],
        };
        let part = cut(quad, [12.0, 0.0, 4.0, 23.0]).expect("seen");
        assert_eq!(part.place, [12.0, 20.0, 4.0, 3.0]);
        assert_eq!(part.source, [102, 200, 4, 3]);
        assert!(cut(quad, [18.0, 0.0, 50.0, 50.0]).is_none());
        let grown = Quad {
            source: [100, 200, 16, 32],
            ..quad
        };
        let part = cut(grown, [12.0, 0.0, 4.0, 23.0]).expect("seen");
        assert_eq!(part.source, [104, 200, 8, 12]);
        let whole = cut(quad, [0.0, 0.0, 50.0, 50.0]).expect("seen");
        assert_eq!((whole.place, whole.source), (quad.place, quad.source));
    }
}
