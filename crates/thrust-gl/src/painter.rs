use crate::device::{Attribute, Buffer, Device, Format, Program, Unit};
use crate::glyphs::{Glyph, Glyphs, SIDE, SOLID};
use crate::programs::paint_source;
use crate::texture::Texture;
use std::mem::size_of;
use thrust_core::Result;
use thrust_core::bytemuck::{Pod, Zeroable, cast_slice};
use thrust_platform::GlContext;
use thrust_raster::backend::{BufferKind, BufferUse, Filter, Pixels, TextureLayout};

const COPIES: usize = 3;
const CORNERS: [u16; 6] = [0, 1, 2, 2, 1, 3];
const ELLIPSIS: char = '…';

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct Quad {
    place: [f32; 4],
    source: [u16; 4],
    color: [u16; 4],
}

pub struct Painter {
    device: Device,
    program: Program,
    corners: Buffer,
    buffers: Vec<Buffer>,
    next: usize,
    letters: Texture,
    glyphs: Glyphs,
    quads: Vec<Quad>,
    lost: usize,
}

fn wide(color: [u8; 4]) -> [u16; 4] {
    color.map(|channel| u16::from(channel) * 257)
}

impl Painter {
    pub fn new(context: GlContext, font: Vec<u8>, capacity: usize) -> Result<Self> {
        let device = Device::new(context)?;
        let source = paint_source(device.can.embedded);
        let program = device.program(&source.name, &source.vertex, &source.fragment)?;
        let corners = device.buffer(BufferKind::Indices, size_of_val(&CORNERS), BufferUse::Fixed)?;
        device.write_buffer(&corners, 0, cast_slice(&CORNERS))?;
        let bytes = capacity * size_of::<Quad>();
        let buffers = (0..COPIES)
            .map(|_| device.buffer(BufferKind::Vertices, bytes, BufferUse::PerFrame))
            .collect::<Result<_>>()?;
        let size = [SIDE as u32; 2];
        let blank = vec![0; SIDE * SIDE];
        let layout = TextureLayout::plain(Pixels::Coverage, size, Filter::Exact, Some(&blank));
        let letters = device.texture(layout)?;
        device.write_texture(&letters, 0, [0, 0, 2, 2], &[255; 4])?;
        Ok(Self {
            device,
            program,
            corners,
            buffers,
            next: 0,
            letters,
            glyphs: Glyphs::new(font)?,
            quads: Vec::with_capacity(capacity),
            lost: 0,
        })
    }

    pub fn describe(&self) -> String {
        self.device.describe()
    }

    pub fn problems(&self) -> u32 {
        self.device.problems()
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
        if self.quads.len() < self.quads.capacity() {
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
        let (device, letters) = (&self.device, &self.letters);
        self.glyphs.get(letter, size, |place, pixels| {
            device.write_texture(letters, 0, place, pixels)
        })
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

    fn draw(&mut self, size: [u32; 2]) -> Result<()> {
        let device = &self.device;
        let buffer = &self.buffers[self.next];
        self.next = (self.next + 1) % COPIES;
        device.write_buffer(buffer, 0, cast_slice(&self.quads))?;
        device.depth_state(false, false, None);
        device.blend(true);
        device.use_program(&self.program);
        let [width, height] = size.map(|side| 1.0 / side.max(1) as f32);
        device.set_texel(&self.program, [width, height, 1.0 / SIDE as f32]);
        device.bind_texture(Unit::Source, &self.letters);
        for (slot, format, offset) in [
            (0, Format::Float, 0),
            (1, Format::Unit16, 16),
            (2, Format::Unit16, 24),
        ] {
            let attribute = Attribute {
                slot,
                count: 4,
                format,
                stride: size_of::<Quad>() as i32,
                offset,
                per_instance: true,
            };
            device.attribute(buffer, &attribute);
        }
        device.bind_indices(&self.corners);
        device.draw_indexed(CORNERS.len() as u32, 0, false, self.quads.len() as u32);
        Ok(())
    }

    pub fn present(&mut self, size: [u32; 2]) -> Result<()> {
        self.device.make_current()?;
        self.device.begin(None, size, true, false);
        self.draw(size)?;
        self.device.present(size)
    }

    pub fn picture(&mut self, size: [u32; 2]) -> Result<Vec<u8>> {
        self.device.make_current()?;
        let layout = TextureLayout::plain(Pixels::Rgba8, size, Filter::Smooth, None);
        let color = self.device.texture(layout)?;
        let target = self.device.picture_target(size, Some(&color), false, 1)?;
        self.device.begin(Some(&target), size, true, false);
        self.draw(size)?;
        let pixels = self.device.read_picture(&target, size);
        self.device.delete_target(target);
        self.device.delete_texture(color);
        self.device.check("picture")?;
        Ok(pixels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use thrust_platform::{GlConfig, GlFlavor, system_font};

    fn painter(capacity: usize) -> Option<Painter> {
        let config = GlConfig {
            flavor: GlFlavor::Desktop,
            debug: true,
            vertical_sync: false,
        };
        let (Ok(context), Some(font)) = (GlContext::offscreen(config), system_font()) else {
            println!("skipped, no OpenGL or no font");
            return None;
        };
        Some(Painter::new(context, font, capacity).expect("painter"))
    }

    #[test]
    fn rectangles_cover_their_pixels_in_order() {
        let Some(mut painter) = painter(8) else { return };
        painter.begin();
        painter.rect([0.0, 0.0, 16.0, 8.0], [10, 20, 30, 255]);
        painter.rect([2.0, 1.0, 3.0, 2.0], [200, 100, 50, 255]);
        let pixels = painter.picture([16, 8]).expect("picture");
        for y in 0..8 {
            for x in 0..16 {
                let inside = (2..5).contains(&x) && (1..3).contains(&y);
                let wanted = if inside { [200, 100, 50] } else { [10, 20, 30] };
                let start = (y * 16 + x) * 4;
                assert_eq!(pixels[start..start + 3], wanted, "{x} {y}");
            }
        }
        assert_eq!(painter.problems(), 0);
    }

    #[test]
    fn long_lines_end_with_an_ellipsis_inside_the_limit() {
        let Some(mut painter) = painter(64) else { return };
        painter.begin();
        let text = "Документы and more";
        let whole = painter.width(text, 16).expect("width");
        assert_eq!(
            painter.text(text, [0.0; 2], 16, [255; 4], whole).expect("text"),
            whole
        );
        painter.begin();
        let short = painter.text(text, [0.0; 2], 16, [255; 4], 60.0).expect("text");
        assert!(short > 40.0 && short <= 60.0, "{short}");
        let pixels = painter.picture([128, 24]).expect("picture");
        let lit =
            |from: usize, to: usize| (0..24).any(|y| (from..to).any(|x| pixels[(y * 128 + x) * 4] > 100));
        assert!(lit(0, 60) && !lit(62, 128));
        assert_eq!(painter.problems(), 0);
    }

    #[test]
    fn what_does_not_fit_is_counted() {
        let Some(mut painter) = painter(2) else { return };
        painter.begin();
        for _ in 0..5 {
            painter.rect([0.0, 0.0, 1.0, 1.0], [255; 4]);
        }
        assert_eq!(painter.lost(), 3);
    }
}
