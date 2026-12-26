use crate::rows::Rows;
use thrust_core::bytemuck::{self, Pod, Zeroable};
use thrust_core::{Error, Result};
use thrust_gpu::{BufferId, BufferKind, Format, Gpu, ImageDesc, ImageId, Scope};

pub const NO_CLIP: [i16; 4] = [0, 0, i16::MAX, i16::MAX];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u32)]
pub enum QuadFill {
    Plain = 0,
    Sharp = 1,
    Smooth = 2,
    Sheet = 3,
}

#[derive(Clone, Copy, PartialEq, Debug, Pod, Zeroable)]
#[repr(C)]
pub struct Quad {
    pub corner: [f32; 2],
    pub along: [f32; 2],
    pub down: [f32; 2],
    pub source: [u16; 4],
    pub clip: [i16; 4],
    pub colors: [[u8; 4]; 2],
    pub border: [u8; 4],
    pub style: u32,
    pub radius: f32,
    pub border_width: f32,
}

impl Quad {
    const TRIANGLE: u32 = 1 << 8;
    const GLOW: u32 = 1 << 9;

    pub fn rect([x, y, width, height]: [f32; 4], color: [u8; 4]) -> Self {
        Self {
            corner: [x, y],
            along: [width, 0.0],
            down: [0.0, height],
            source: [0; 4],
            clip: NO_CLIP,
            colors: [color; 2],
            border: [0; 4],
            style: QuadFill::Plain as u32,
            radius: 0.0,
            border_width: 0.0,
        }
    }

    pub fn line(from: [f32; 2], to: [f32; 2], width: f32, color: [u8; 4]) -> Self {
        let along = [to[0] - from[0], to[1] - from[1]];
        let length = along[0].hypot(along[1]).max(1e-6);
        let down = [-along[1] / length * width, along[0] / length * width];
        Self {
            corner: [from[0] - down[0] * 0.5, from[1] - down[1] * 0.5],
            along,
            down,
            ..Self::rect([0.0; 4], color)
        }
    }

    pub fn triangle([a, b, c]: [[f32; 2]; 3], color: [u8; 4]) -> Self {
        Self {
            corner: a,
            along: [b[0] - a[0], b[1] - a[1]],
            down: [c[0] - a[0], c[1] - a[1]],
            style: QuadFill::Plain as u32 | Self::TRIANGLE,
            ..Self::rect([0.0; 4], color)
        }
    }

    #[must_use]
    pub fn filled(self, fill: QuadFill, source: [u16; 4]) -> Self {
        let style = self.style & !255 | fill as u32;
        Self {
            source,
            style,
            border: [255; 4],
            border_width: 0.0,
            ..self
        }
    }

    #[must_use]
    pub fn washed(self, saturation: f32, brightness: f32) -> Self {
        let lost = |share: f32| ((1.0 - share).clamp(0.0, 1.0) * 255.0).round() as u32;
        let style = self.style & 0xffff | lost(saturation) << 16 | lost(brightness) << 24;
        Self { style, ..self }
    }

    #[must_use]
    pub fn glowing(self) -> Self {
        Self {
            style: self.style | Self::GLOW,
            ..self
        }
    }
}

pub struct QuadsDesc<'a> {
    pub limit: usize,
    pub atlas: [u32; 2],
    pub pixels: &'a [u8],
    pub sheet: [u32; 2],
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct QuadPush {
    quads: u64,
    sheet: u64,
    size: [u32; 2],
    sheet_size: [u32; 2],
    atlas: u32,
    paper_white: f32,
}

pub struct Quads {
    pub(crate) scope: Scope,
    list: Vec<Quad>,
    limit: usize,
    dropped: usize,
    atlas: ImageId,
    sheet: Vec<[u8; 4]>,
    sheet_size: [u32; 2],
    stale: [Rows; 2],
    buffers: [BufferId; 2],
    sheets: [BufferId; 2],
}

impl Quads {
    pub(crate) fn new(gpu: &mut Gpu, desc: &QuadsDesc<'_>) -> Result<Self> {
        if desc.limit == 0 || desc.sheet.contains(&0) {
            return Err(Error::new("render.quads", "the limit and the sheet need a size"));
        }
        let [width, height] = desc.atlas;
        let atlas = gpu.upload(|gpu, uploader| {
            uploader.image(
                gpu,
                ImageDesc {
                    width,
                    height,
                    mips: 1,
                    format: Format::Rgba8Unorm,
                },
                desc.pixels,
            )
        })?;
        let texels = desc.sheet[0] as usize * desc.sheet[1] as usize;
        let bytes = (desc.limit * size_of::<Quad>()) as u64;
        let mut upload = |bytes| gpu.create_buffer(bytes, BufferKind::Shared);
        let rows = Rows::first(desc.sheet[1] as usize);
        Ok(Self {
            scope: Scope::default(),
            list: Vec::with_capacity(desc.limit),
            limit: desc.limit,
            dropped: 0,
            atlas,
            sheet: vec![[0; 4]; texels],
            sheet_size: desc.sheet,
            stale: [rows, rows],
            buffers: [upload(bytes)?, upload(bytes)?],
            sheets: [upload(texels as u64 * 4)?, upload(texels as u64 * 4)?],
        })
    }

    pub fn clear(&mut self) {
        self.list.clear();
        self.dropped = 0;
    }

    pub fn push(&mut self, quad: Quad) {
        if self.list.len() < self.limit {
            self.list.push(quad);
        } else {
            self.dropped += 1;
        }
    }

    pub fn extend(&mut self, quads: &[Quad]) {
        let room = quads.len().min(self.limit - self.list.len());
        self.list.extend_from_slice(&quads[..room]);
        self.dropped += quads.len() - room;
    }

    pub fn list(&self) -> &[Quad] {
        &self.list
    }

    pub fn dropped(&self) -> usize {
        self.dropped
    }

    pub fn paint(&mut self, [x, y, width, height]: [u32; 4], pixels: &[[u8; 4]]) {
        let [across, deep] = self.sheet_size;
        let fits = x + width <= across && y + height <= deep;
        if !fits || width == 0 || pixels.len() != width as usize * height as usize {
            return;
        }
        for (row, line) in (y as usize..).zip(pixels.chunks_exact(width as usize)) {
            let start = row * across as usize + x as usize;
            self.sheet[start..start + line.len()].copy_from_slice(line);
        }
        for rows in &mut self.stale {
            rows.widen(y as usize..(y + height) as usize);
        }
    }

    pub(crate) fn upload(&mut self, gpu: &mut Gpu) -> Result<()> {
        let slot = gpu.frame_slot();
        let rows = self.stale[slot].take();
        if !rows.is_empty() {
            let across = self.sheet_size[0] as usize;
            let texels = rows.start * across..rows.end * across;
            let bytes = bytemuck::cast_slice(&self.sheet[texels.clone()]);
            gpu.write(self.sheets[slot], texels.start as u64 * 4, bytes)?;
        }
        if self.list.is_empty() {
            return Ok(());
        }
        gpu.write(self.buffers[slot], 0, bytemuck::cast_slice(&self.list))
    }

    pub(crate) fn push_data(&self, gpu: &Gpu, size: [u32; 2], paper_white: Option<f32>) -> Result<QuadPush> {
        let slot = gpu.frame_slot();
        Ok(QuadPush {
            quads: gpu.address(self.buffers[slot])?,
            sheet: gpu.address(self.sheets[slot])?,
            size,
            sheet_size: self.sheet_size,
            atlas: self.atlas.slot(),
            paper_white: paper_white.unwrap_or(0.0),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_lies_around_its_path_and_a_triangle_keeps_its_corners() {
        let line = Quad::line([2.0, 5.0], [12.0, 5.0], 2.0, [255; 4]);
        assert_eq!(
            (line.corner, line.along, line.down),
            ([2.0, 4.0], [10.0, 0.0], [0.0, 2.0])
        );
        let triangle = Quad::triangle([[1.0, 1.0], [5.0, 1.0], [1.0, 9.0]], [255; 4]);
        assert_eq!((triangle.along, triangle.down), ([4.0, 0.0], [0.0, 8.0]));
        assert_eq!(size_of::<Quad>(), 64);
        assert_eq!(size_of::<QuadPush>(), 40);
    }

    #[test]
    fn the_fill_changes_only_the_fill() {
        let glow = Quad::rect([0.0; 4], [1; 4]).glowing();
        let smooth = glow.filled(QuadFill::Smooth, [1, 2, 3, 4]);
        assert_eq!(smooth.style, QuadFill::Smooth as u32 | Quad::GLOW);
        let washed = smooth.washed(0.0, 0.5);
        assert_eq!(washed.style, smooth.style | 255 << 16 | 128 << 24);
        assert_eq!(washed.washed(1.0, 1.0), smooth);
    }
}
