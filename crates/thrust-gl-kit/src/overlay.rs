use crate::buffer::{Attribute, Field, Geometry, Instances, Layout};
use crate::context::{Blend, Gl, Raster};
use crate::glyphs;
use crate::program::Program;
use bytemuck::{Pod, Zeroable};
use thrust_core::Result;

const HEIGHT: f32 = 720.0;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Stroke {
    ends: [f32; 4],
    color: [f32; 4],
    shape: [f32; 4],
}

const fn float(location: u32, count: u8, offset: u32) -> Attribute {
    Attribute {
        location,
        field: Field::Float(count),
        offset,
    }
}

const CORNER: Layout = Layout {
    attributes: &[float(0, 2, 0)],
    stride: 8,
};
const STROKE: Layout = Layout {
    attributes: &[float(1, 4, 0), float(2, 4, 16), float(3, 4, 32)],
    stride: 48,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Align {
    Left,
    Center,
    Right,
}

pub struct Overlay {
    program: Program,
    corners: Geometry<[f32; 2]>,
    buffer: Instances<Stroke>,
    strokes: Vec<Stroke>,
    width: f32,
}

impl Overlay {
    pub fn new(gl: &Gl, capacity: usize) -> Result<Self> {
        Ok(Self {
            program: Program::new(
                gl,
                "overlay",
                &[include_str!("../shaders/overlay_vertex.glsl")],
                &[include_str!("../shaders/overlay_fragment.glsl")],
                &[],
                &[],
            )?,
            corners: Geometry::new(
                gl,
                &CORNER,
                &[[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]],
                &[0, 1, 2, 0, 2, 3],
            )?,
            buffer: Instances::new(gl, &STROKE, capacity)?,
            strokes: Vec::with_capacity(capacity),
            width: HEIGHT,
        })
    }

    pub fn begin(&mut self, screen: [u32; 2]) -> [f32; 2] {
        self.strokes.clear();
        self.width = HEIGHT * screen[0] as f32 / screen[1].max(1) as f32;
        [self.width, HEIGHT]
    }

    fn push(&mut self, stroke: Stroke) {
        if self.strokes.len() < self.strokes.capacity() {
            self.strokes.push(stroke);
        }
    }

    pub fn line(&mut self, from: [f32; 2], to: [f32; 2], width: f32, color: [f32; 4], glow: f32) {
        self.push(Stroke {
            ends: [from[0], from[1], to[0], to[1]],
            color,
            shape: [width * 0.5, glow, 0.0, 0.0],
        });
    }

    pub fn bar(&mut self, corner: [f32; 2], size: [f32; 2], color: [f32; 4]) {
        let middle = corner[1] + size[1] * 0.5;
        self.push(Stroke {
            ends: [corner[0], middle, corner[0] + size[0], middle],
            color,
            shape: [size[1] * 0.5, 0.0, 1.0, 0.0],
        });
    }

    pub fn ring(
        &mut self,
        center: [f32; 2],
        radius: f32,
        sides: u32,
        width: f32,
        color: [f32; 4],
        glow: f32,
    ) {
        let point = |index: u32| {
            let angle = index as f32 / sides as f32 * std::f32::consts::TAU;
            [center[0] + angle.cos() * radius, center[1] + angle.sin() * radius]
        };
        for index in 0..sides {
            self.line(point(index), point(index + 1), width, color, glow);
        }
    }

    pub fn text_width(text: &str, size: f32) -> f32 {
        let letters = text.chars().count().max(1) as f32;
        (letters * glyphs::ADVANCE - (glyphs::ADVANCE - glyphs::WIDTH)) * size / glyphs::HEIGHT
    }

    pub fn text(&mut self, text: &str, place: [f32; 2], size: f32, align: Align, color: [f32; 4], glow: f32) {
        let share = match align {
            Align::Left => 0.0,
            Align::Center => 0.5,
            Align::Right => 1.0,
        };
        let unit = size / glyphs::HEIGHT;
        let mut left = place[0] - Self::text_width(text, size) * share;
        for letter in text.chars() {
            let point = |[x, y]: [f32; 2]| [left + x * unit, place[1] + (glyphs::HEIGHT - y) * unit];
            for [from, to] in glyphs::segments(letter) {
                self.line(point(from), point(to), (size * 0.1).max(1.4), color, glow);
            }
            left += glyphs::ADVANCE * unit;
        }
    }

    pub fn draw(&mut self, gl: &Gl) {
        self.buffer.write(gl, &self.strokes);
        gl.begin(None, None);
        let raster = Raster {
            blend: Blend::Premultiplied,
            ..Raster::SCREEN
        };
        self.program.bind(gl, raster, &[]);
        self.program.params(gl, &[[self.width, HEIGHT, 0.0, 0.0]]);
        self.corners
            .draw_instances(gl, &self.buffer, 0..self.strokes.len());
    }
}
