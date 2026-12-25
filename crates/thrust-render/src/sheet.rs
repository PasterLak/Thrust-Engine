use crate::letters::{Letter, Letters};
use thrust_core::Result;
use thrust_core::bytemuck::{Pod, Zeroable, bytes_of, cast_slice};
use thrust_core::math::{Affine2, Vec2, vec2};
use thrust_gpu::{BufferId, BufferKind, Commands, Gpu, ImageId};

pub const MAX_MARKS: usize = 1 << 16;
const FIRST_ROOM: usize = 1 << 8;
const SHAPE: u32 = 0;
const SMOOTH: u32 = 1;
const CRISP: u32 = 2;
const TEXT: u32 = 3;
const EVERYWHERE: [u16; 4] = [0, 0, u16::MAX, u16::MAX];

#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
struct Mark {
    center: Vec2,
    half: Vec2,
    axis: Vec2,
    radius: f32,
    border: f32,
    source: [u16; 4],
    color: u32,
    edge: u32,
    clip: [u16; 4],
    picture: u32,
    kind: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Shape {
    pub place: [f32; 4],
    pub turn: f32,
    pub radius: f32,
    pub border: f32,
    pub color: [u8; 4],
    pub edge: [u8; 4],
}

#[derive(Clone, Copy, Debug)]
pub struct Sprite {
    pub picture: ImageId,
    pub place: [f32; 4],
    pub source: [f32; 4],
    pub turn: f32,
    pub radius: f32,
    pub tint: [u8; 4],
    pub crisp: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub font: usize,
    pub size: f32,
    pub color: [u8; 4],
    pub outline: f32,
    pub edge: [u8; 4],
}

pub struct Sheet {
    marks: Vec<Mark>,
    letters: Letters,
    clip: [u16; 4],
    transform: Affine2,
    axis: Vec2,
    scale: f32,
    room: usize,
    buffers: Option<[BufferId; 2]>,
}

impl Default for Shape {
    fn default() -> Self {
        Self {
            place: [0.0; 4],
            turn: 0.0,
            radius: 0.0,
            border: 0.0,
            color: [255; 4],
            edge: [0, 0, 0, 255],
        }
    }
}

impl Sprite {
    pub fn new(picture: ImageId, place: [f32; 4]) -> Self {
        Self {
            picture,
            place,
            source: [0.0, 0.0, 1.0, 1.0],
            turn: 0.0,
            radius: 0.0,
            tint: [255; 4],
            crisp: false,
        }
    }
}

impl Default for Style {
    fn default() -> Self {
        Self {
            font: 0,
            size: 16.0,
            color: [255; 4],
            outline: 0.0,
            edge: [0, 0, 0, 255],
        }
    }
}

impl Default for Sheet {
    fn default() -> Self {
        Self {
            marks: Vec::new(),
            letters: Letters::default(),
            clip: EVERYWHERE,
            transform: Affine2::IDENTITY,
            axis: Vec2::X,
            scale: 1.0,
            room: 0,
            buffers: None,
        }
    }
}

impl Sheet {
    pub fn add_font(&mut self, bytes: &[u8]) -> Result<usize> {
        self.letters.add_font(bytes)
    }

    pub fn clip(&mut self, area: Option<[f32; 4]>) -> &mut Self {
        self.clip = area.map_or(EVERYWHERE, |[x, y, width, height]| {
            [x, y, x + width, y + height].map(|side| side.round().clamp(0.0, 65535.0) as u16)
        });
        self
    }

    pub fn look(&mut self, transform: Affine2) -> &mut Self {
        let along = transform.matrix2.x_axis;
        self.scale = along.length();
        self.axis = along.normalize_or(Vec2::X);
        self.transform = transform;
        self
    }

    pub fn shape(&mut self, shape: &Shape) -> &mut Self {
        let mark = self.mark(shape.place, shape.turn, SHAPE);
        self.push(Mark {
            radius: shape.radius * self.scale,
            border: shape.border * self.scale,
            color: u32::from_le_bytes(shape.color),
            edge: u32::from_le_bytes(shape.edge),
            ..mark
        });
        self
    }

    pub fn rect(&mut self, place: [f32; 4], color: [u8; 4]) -> &mut Self {
        self.shape(&Shape {
            place,
            color,
            ..Shape::default()
        })
    }

    pub fn circle(&mut self, center: Vec2, radius: f32, color: [u8; 4]) -> &mut Self {
        let corner = center - radius;
        self.shape(&Shape {
            place: [corner.x, corner.y, radius * 2.0, radius * 2.0],
            radius,
            color,
            ..Shape::default()
        })
    }

    pub fn line(&mut self, from: Vec2, to: Vec2, width: f32, color: [u8; 4]) -> &mut Self {
        let (middle, along) = ((from + to) * 0.5, to - from);
        let size = vec2(along.length() + width, width);
        let corner = middle - size * 0.5;
        self.shape(&Shape {
            place: [corner.x, corner.y, size.x, size.y],
            turn: along.to_angle(),
            radius: width * 0.5,
            color,
            ..Shape::default()
        })
    }

    pub fn sprite(&mut self, sprite: &Sprite) -> &mut Self {
        let kind = if sprite.crisp { CRISP } else { SMOOTH };
        let mark = self.mark(sprite.place, sprite.turn, kind);
        self.push(Mark {
            radius: sprite.radius * self.scale,
            source: sprite
                .source
                .map(|side| (side.clamp(0.0, 1.0) * 65535.0).round() as u16),
            color: u32::from_le_bytes(sprite.tint),
            picture: sprite.picture.slot(),
            ..mark
        });
        self
    }

    pub fn width(&mut self, text: &str, style: &Style) -> f32 {
        let widths = text.split('\n').map(|line| {
            if let Some(line) = self.letters.line(style.font, line) {
                return line.width;
            }
            let (mut width, mut before) = (0.0, None);
            for letter in line.chars() {
                let Some(found) = self.letters.get(style.font, letter) else {
                    continue;
                };
                width += self.letters.kern(before, found) + found.advance;
                before = Some(found);
            }
            width
        });
        widths.fold(0.0, f32::max) * style.size
    }

    pub fn text(&mut self, text: &str, [left, baseline]: [f32; 2], style: &Style) -> &mut Self {
        let size = style.size;
        let mut start = vec2(left, baseline);
        for line in text.split('\n') {
            if let Some(line) = self.letters.line(style.font, line) {
                for index in line.first..line.first + line.count {
                    if let Some((letter, sign)) = self.letters.shaped(index) {
                        self.letter(letter, start + Vec2::from(sign.place) * size, style);
                    }
                }
            } else {
                let (mut pen, mut before) = (start, None);
                for letter in line.chars() {
                    let Some(found) = self.letters.get(style.font, letter) else {
                        continue;
                    };
                    pen.x += self.letters.kern(before, found) * size;
                    before = Some(found);
                    self.letter(found, pen, style);
                    pen.x += found.advance * size;
                }
            }
            start.y += self.letters.line_height(style.font) * size;
        }
        self
    }

    fn letter(&mut self, letter: Letter, pen: Vec2, style: &Style) {
        if letter.count == 0 {
            return;
        }
        let corner = pen + (letter.middle - letter.half) * style.size;
        let sides = letter.half * style.size * 2.0;
        let mark = self.mark([corner.x, corner.y, sides.x, sides.y], 0.0, TEXT);
        self.push(Mark {
            radius: style.size * self.scale,
            border: style.outline * self.scale,
            source: [letter.first as u16, (letter.first >> 16) as u16, letter.count, 0],
            color: u32::from_le_bytes(style.color),
            edge: u32::from_le_bytes(style.edge),
            ..mark
        });
    }

    pub fn count(&self) -> usize {
        self.marks.len()
    }

    fn mark(&self, [x, y, width, height]: [f32; 4], turn: f32, kind: u32) -> Mark {
        let half = vec2(width, height) * 0.5;
        Mark {
            center: self.transform.transform_point2(vec2(x, y) + half),
            half: half * self.scale,
            axis: self.axis.rotate(Vec2::from_angle(turn)),
            clip: self.clip,
            kind,
            ..Mark::zeroed()
        }
    }

    fn push(&mut self, mark: Mark) {
        if self.marks.len() < MAX_MARKS && mark.center.is_finite() && mark.half.is_finite() {
            self.marks.push(mark);
        }
    }

    pub(crate) fn clear(&mut self) {
        self.marks.clear();
        self.clip = EVERYWHERE;
        self.look(Affine2::IDENTITY);
        self.letters.begin();
    }

    pub(crate) fn prepare(&mut self, gpu: &mut Gpu) -> Result<Option<u64>> {
        if self.marks.is_empty() {
            return Ok(None);
        }
        let wanted = self.marks.len() + 1;
        let buffers = match self.buffers.filter(|_| wanted <= self.room) {
            Some(buffers) => buffers,
            None => {
                for buffer in self.buffers.take().into_iter().flatten() {
                    gpu.release_buffer(buffer)?;
                }
                self.room = wanted.next_power_of_two().max(FIRST_ROOM);
                let bytes = (self.room * size_of::<Mark>()) as u64;
                [
                    gpu.create_buffer(bytes, BufferKind::Upload)?,
                    gpu.create_buffer(bytes, BufferKind::Upload)?,
                ]
            }
        };
        self.buffers = Some(buffers);
        let head = [self.letters.address(gpu)?, 0];
        let buffer = buffers[gpu.frame_slot()];
        gpu.write(buffer, 0, bytes_of(&head))?;
        gpu.write(buffer, size_of::<Mark>() as u64, cast_slice(&self.marks))?;
        gpu.address(buffer).map(Some)
    }

    pub(crate) fn upload(&mut self, commands: &mut Commands<'_>) -> Result<()> {
        self.letters.upload(commands)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_view_moves_scales_and_turns_what_is_drawn_after_it() {
        let mut sheet = Sheet::default();
        let quarter = std::f32::consts::FRAC_PI_2;
        sheet.look(Affine2::from_scale_angle_translation(
            Vec2::splat(2.0),
            quarter,
            vec2(100.0, 50.0),
        ));
        sheet.rect([-1.0, -3.0, 2.0, 6.0], [255; 4]);
        sheet.clear();
        sheet.look(Affine2::from_scale(Vec2::splat(2.0)));
        sheet.circle(vec2(5.0, 5.0), 1.5, [255; 4]);
        let mark = sheet.marks[0];
        assert_eq!((mark.center, mark.half), (vec2(10.0, 10.0), Vec2::splat(3.0)));
        assert_eq!(mark.radius, 3.0);
    }

    #[test]
    fn a_line_reaches_both_ends_and_the_clip_stays_until_it_is_taken_away() {
        let mut sheet = Sheet::default();
        sheet.clip(Some([10.0, 20.0, 30.0, 40.0]));
        sheet.line(vec2(0.0, 0.0), vec2(0.0, 10.0), 2.0, [255; 4]);
        sheet.clip(None).rect([0.0; 4], [0; 4]);
        let mark = sheet.marks[0];
        assert_eq!((mark.half, mark.clip), (vec2(6.0, 1.0), [10, 20, 40, 60]));
        assert!(mark.axis.distance(Vec2::Y) < 1e-6);
        assert_eq!(sheet.marks[1].clip, EVERYWHERE);
    }

    #[test]
    fn a_full_sheet_takes_no_more() {
        let mut sheet = Sheet::default();
        for _ in 0..MAX_MARKS + 5 {
            sheet.rect([0.0; 4], [0; 4]);
        }
        sheet.clear();
        sheet.rect([f32::NAN; 4], [0; 4]);
        assert_eq!(sheet.count(), 0);
    }
}
