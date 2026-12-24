use ab_glyph::{Font, FontVec, GlyphId, OutlineCurve, Point};
use std::collections::HashMap;
use thrust_core::bytemuck::cast_slice;
use thrust_core::math::{Vec2, vec2};
use thrust_core::{Error, Result};
use thrust_gpu::{BufferId, BufferKind, Commands, Gpu};

type Curve = [[i16; 2]; 3];

const STEPS: f32 = 8192.0;
const ROOM: usize = 1 << 20;
const MOST: usize = ROOM / size_of::<Curve>();

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Letter {
    pub first: u32,
    pub count: u16,
    pub middle: Vec2,
    pub half: Vec2,
    pub advance: f32,
    glyph: GlyphId,
}

#[derive(Default)]
pub(crate) struct Letters {
    fonts: Vec<FontVec>,
    known: HashMap<(usize, char), Letter>,
    curves: Vec<Curve>,
    sent: usize,
    full: bool,
    buffer: Option<BufferId>,
}

impl Letters {
    pub fn add_font(&mut self, bytes: &[u8]) -> Result<usize> {
        let font = FontVec::try_from_vec(bytes.to_vec())
            .map_err(|error| Error::new("render.font", error.to_string()))?;
        self.fonts.push(font);
        Ok(self.fonts.len() - 1)
    }

    pub fn get(&mut self, font: usize, letter: char) -> Option<Letter> {
        if let Some(known) = self.known.get(&(font, letter)) {
            return Some(*known);
        }
        let source = self.fonts.get(font)?;
        let em = em(source);
        let glyph = source.glyph_id(letter);
        let mut made = Letter {
            advance: source.h_advance_unscaled(glyph) / em,
            glyph,
            ..Letter::default()
        };
        let mut shape = Vec::new();
        for curve in source.outline(glyph).iter().flat_map(|outline| &outline.curves) {
            bend(curve, em, &mut shape);
        }
        if !shape.is_empty() {
            if self.curves.len() + shape.len() > MOST {
                self.full = true;
                return None;
            }
            let points = || shape.iter().flatten().copied();
            let low = points().fold(Vec2::INFINITY, Vec2::min);
            let high = points().fold(Vec2::NEG_INFINITY, Vec2::max);
            made.first = self.curves.len() as u32;
            made.count = shape.len().min(usize::from(u16::MAX)) as u16;
            made.middle = (low + high) * 0.5;
            made.half = (high - low) * 0.5;
            let pack = |point: Vec2| {
                ((point - made.middle) * STEPS)
                    .round()
                    .to_array()
                    .map(|side| side as i16)
            };
            self.curves.extend(shape.iter().map(|curve| curve.map(pack)));
        }
        self.known.insert((font, letter), made);
        Some(made)
    }

    pub fn kern(&self, font: usize, before: Option<Letter>, letter: Letter) -> f32 {
        let pair = before.zip(self.fonts.get(font));
        pair.map_or(0.0, |(before, font)| {
            font.kern_unscaled(before.glyph, letter.glyph) / em(font)
        })
    }

    pub fn line_height(&self, font: usize) -> f32 {
        self.fonts.get(font).map_or(1.2, |font| {
            (font.height_unscaled() + font.line_gap_unscaled()) / em(font)
        })
    }

    pub fn begin(&mut self) {
        if std::mem::take(&mut self.full) {
            self.known.clear();
            self.curves.clear();
            self.sent = 0;
        }
    }

    pub fn address(&mut self, gpu: &mut Gpu) -> Result<u64> {
        if self.curves.is_empty() {
            return Ok(0);
        }
        let buffer = match self.buffer {
            Some(buffer) => buffer,
            None => gpu.create_buffer(ROOM as u64, BufferKind::Device)?,
        };
        self.buffer = Some(buffer);
        gpu.address(buffer)
    }

    pub fn upload(&mut self, commands: &mut Commands<'_>) -> Result<()> {
        if let Some(buffer) = self.buffer.filter(|_| self.sent < self.curves.len()) {
            let start = self.sent * size_of::<Curve>();
            commands.settle();
            commands.write_buffer_at(buffer, start as u64, cast_slice(&self.curves[self.sent..]))?;
            commands.settle();
            self.sent = self.curves.len();
        }
        Ok(())
    }
}

fn em(font: &FontVec) -> f32 {
    font.units_per_em().unwrap_or(1000.0)
}

fn bend(curve: &OutlineCurve, em: f32, shape: &mut Vec<[Vec2; 3]>) {
    let place = |point: &Point| vec2(point.x, -point.y) / em;
    match curve {
        OutlineCurve::Line(from, to) => {
            let [from, to] = [from, to].map(place);
            shape.push([from, (from + to) * 0.5, to]);
        }
        OutlineCurve::Quad(from, pull, to) => shape.push([from, pull, to].map(place)),
        OutlineCurve::Cubic(from, first, second, to) => {
            let mut rest = [from, first, second, to].map(place);
            for parts in [4.0, 3.0, 2.0, 1.0] {
                let [head, tail] = split(rest, 1.0 / parts);
                let pull = (head[1] + head[2]) * 0.75 - (head[0] + head[3]) * 0.25;
                shape.push([head[0], pull, head[3]]);
                rest = tail;
            }
        }
    }
}

fn split([a, b, c, d]: [Vec2; 4], share: f32) -> [[Vec2; 4]; 2] {
    let [ab, bc, cd] = [a.lerp(b, share), b.lerp(c, share), c.lerp(d, share)];
    let [abc, bcd] = [ab.lerp(bc, share), bc.lerp(cd, share)];
    let middle = abc.lerp(bcd, share);
    [[a, ab, abc, middle], [middle, bcd, cd, d]]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_font_gives_no_letter() {
        assert_eq!(Letters::default().get(0, 'a'), None);
        assert!(Letters::default().add_font(&[1, 2, 3]).is_err());
    }

    #[test]
    fn four_simple_curves_follow_a_cubic_one() {
        let points = [(0.0, 0.0), (0.0, 552.0), (448.0, 1000.0), (1000.0, 1000.0)];
        let [a, b, c, d] = points.map(|(x, y)| Point { x, y });
        let mut shape = Vec::new();
        bend(&OutlineCurve::Cubic(a, b, c, d), 1000.0, &mut shape);
        assert_eq!(
            (shape.len(), shape[0][0], shape[3][2]),
            (4, vec2(0.0, 0.0), vec2(1.0, -1.0))
        );
        for [from, pull, to] in shape {
            let middle = (from + pull * 2.0 + to) * 0.25;
            assert!((middle.distance(vec2(1.0, 0.0)) - 1.0).abs() < 1e-3);
        }
    }

    #[test]
    fn outlines_of_a_letter_close() {
        let Some(bytes) = thrust_platform::system_font() else {
            return;
        };
        let mut letters = Letters::default();
        letters.add_font(&bytes).unwrap();
        let found = letters.get(0, 'o').unwrap();
        assert!(found.count > 7 && found.half.x > 0.1 && found.advance > found.half.x);
        assert_eq!(letters.get(0, 'o'), Some(found));
        let sum = letters.curves.iter().fold([0i32; 2], |sum, [from, _, to]| {
            [0, 1].map(|side| sum[side] + i32::from(to[side]) - i32::from(from[side]))
        });
        assert_eq!(sum, [0, 0]);
    }
}
