use crate::letters::{Letter, Letters};
use crate::pen::picture_id;
use thrust_core::Result;
use thrust_core::bytemuck::{Pod, Zeroable, bytes_of, cast_slice};
use thrust_core::math::{Affine2, Vec2, vec2};
use thrust_gpu::{BufferId, BufferKind, Commands, Gpu, ImageId};
use thrust_text::{Align, cut, next_line, reads_from_right};
use thrust_ui::Picture;

pub const MAX_MARKS: usize = 1 << 16;
const FIRST_ROOM: usize = 1 << 8;
const SHAPE: u32 = 0;
const SMOOTH: u32 = 1;
const CRISP: u32 = 2;
const TEXT: u32 = 3;
const ELLIPSIS: &str = "…";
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
        let picture = Picture {
            id: picture_id(sprite.picture),
            place: sprite.place,
            source: sprite.source,
            tint: sprite.tint,
            radius: sprite.radius,
            crisp: sprite.crisp,
        };
        self.print(&picture, sprite.turn);
        self
    }

    pub(crate) fn print(&mut self, sprite: &Picture, turn: f32) {
        let kind = if sprite.crisp { CRISP } else { SMOOTH };
        let mark = self.mark(sprite.place, turn, kind);
        self.push(Mark {
            radius: sprite.radius * self.scale,
            source: sprite
                .source
                .map(|side| (side.clamp(0.0, 1.0) * 65535.0).round() as u16),
            color: u32::from_le_bytes(sprite.tint),
            picture: sprite.id.0,
            ..mark
        });
    }

    pub fn width(&mut self, text: &str, style: &Style) -> f32 {
        let lines = text.split('\n');
        let widths = lines.map(|line| self.letters.width(style.font, line, None));
        widths.fold(0.0, f32::max) * style.size
    }

    pub fn text(&mut self, text: &str, [left, baseline]: [f32; 2], style: &Style) -> &mut Self {
        let step = self.letters.line_height(style.font) * style.size;
        for (row, line) in text.split('\n').enumerate() {
            self.write(line, vec2(left, baseline + row as f32 * step), style, None);
        }
        self
    }

    pub fn label(
        &mut self,
        text: &str,
        [left, baseline, width]: [f32; 3],
        align: Align,
        style: &Style,
    ) -> f32 {
        let turned = Some(reads_from_right(text));
        let (mut shown, mut dots) = (text, 0.0);
        let mut wide = self.letters.width(style.font, text, turned) * style.size;
        if wide > width {
            dots = self.letters.width(style.font, ELLIPSIS, None) * style.size;
            if dots > width {
                return 0.0;
            }
            let measure = |part: &str| self.letters.width(style.font, part, turned) * style.size;
            shown = &text[..cut(text, width - dots, measure)];
            wide = self.letters.width(style.font, shown, turned) * style.size;
        }
        let from_right = turned == Some(true);
        let start = left + (width - wide - dots) * align.share(from_right);
        let [words, ending] = if from_right {
            [start + dots, start]
        } else {
            [start, start + wide]
        };
        self.write(shown, vec2(words, baseline), style, turned);
        if dots > 0.0 {
            self.write(ELLIPSIS, vec2(ending, baseline), style, None);
        }
        wide + dots
    }

    pub fn paragraph(
        &mut self,
        text: &str,
        [left, top, width]: [f32; 3],
        align: Align,
        style: &Style,
    ) -> Vec2 {
        let first = top + self.letters.ascent(style.font) * style.size;
        self.lines(text, width, style, |sheet, line, [wide, down], from_right| {
            let start = vec2(left + (width - wide) * align.share(from_right), first + down);
            sheet.write(line, start, style, Some(from_right));
        })
    }

    pub fn measure(&mut self, text: &str, width: f32, style: &Style) -> Vec2 {
        self.lines(text, width, style, |_, _, _, _| {})
    }

    fn lines(
        &mut self,
        text: &str,
        width: f32,
        style: &Style,
        mut each: impl FnMut(&mut Self, &str, [f32; 2], bool),
    ) -> Vec2 {
        let step = self.letters.line_height(style.font) * style.size;
        let mut size = Vec2::ZERO;
        for mut rest in text.split('\n') {
            let from_right = reads_from_right(rest);
            loop {
                let (shown, next) = next_line(rest, width, |part| {
                    self.letters.width(style.font, part, Some(from_right)) * style.size
                });
                let line = &rest[..shown];
                let wide = self.letters.width(style.font, line, Some(from_right)) * style.size;
                each(self, line, [wide, size.y], from_right);
                size = vec2(size.x.max(wide), size.y + step);
                rest = &rest[next..];
                if rest.is_empty() {
                    break;
                }
            }
        }
        size
    }

    fn write(&mut self, line: &str, start: Vec2, style: &Style, from_right: Option<bool>) {
        if let Some(line) = self.letters.line(style.font, line, from_right) {
            for index in line.first..line.first + line.count {
                if let Some((letter, sign)) = self.letters.shaped(index) {
                    self.letter(letter, start + Vec2::from(sign.place) * style.size, style);
                }
            }
            return;
        }
        let (mut pen, mut before) = (start, None);
        for letter in line.chars() {
            let Some(found) = self.letters.get(style.font, letter) else {
                continue;
            };
            pen.x += self.letters.kern(before, found) * style.size;
            before = Some(found);
            self.letter(found, pen, style);
            pen.x += found.advance * style.size;
        }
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
    fn a_paragraph_stays_in_its_width_on_its_side() {
        const ARABIC: &[u8] = include_bytes!("../../thrust-text/tests/fonts/arabic.ttf");
        let Some(font) = thrust_platform::system_font() else {
            return;
        };
        let mut sheet = Sheet::default();
        sheet.add_font(&font).unwrap();
        sheet.add_font(ARABIC).unwrap();
        let style = Style::default();
        let latin = "Several words that need more than one line\n\nand an end";
        let arabic = "السلام عليكم السلام عليكم السلام عليكم";
        for (text, align, side) in [
            (latin, Align::Start, 0),
            (latin, Align::End, 1),
            (arabic, Align::Start, 1),
            (arabic, Align::End, 0),
        ] {
            sheet.clear();
            let size = sheet.paragraph(text, [50.0, 20.0, 120.0], align, &style);
            assert_eq!(size, sheet.measure(text, 120.0, &style));
            assert!(size.x <= 120.0 && size.y > style.size * 2.0, "{size}");
            let ends = sheet.marks.iter();
            let ends = ends.map(|mark| [mark.center.x - mark.half.x, mark.center.x + mark.half.x]);
            let [low, high] = ends.fold([f32::MAX, f32::MIN], |all, one| {
                [all[0].min(one[0]), all[1].max(one[1])]
            });
            assert!(low > 46.0 && high < 174.0, "{low} {high}");
            let near = [low - 50.0, 170.0 - high][side];
            assert!(near.abs() < 4.0, "{text} {align:?} {near}");
        }
        let whole = sheet.width("A line To AV", &style);
        let line = sheet.measure("A line", 1000.0, &style).y;
        assert_eq!(sheet.measure("A line To AV", whole, &style), vec2(whole, line));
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
