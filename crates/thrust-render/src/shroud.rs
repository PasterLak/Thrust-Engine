use std::ops::Range;
use thrust_core::Result;
use thrust_core::bytemuck::{Pod, Zeroable, bytes_of};
use thrust_gpu::{BufferId, BufferKind, Gpu};

#[derive(Clone, Copy, Debug)]
pub struct ShroudDesc {
    pub origin: [f32; 2],
    pub extent: [f32; 2],
    pub cells: [u32; 2],
    pub dim_brightness: f32,
    pub dim_saturation: f32,
    pub dim_gamma: f32,
    pub dark_brightness: f32,
    pub outside_value: f32,
    pub outside_fade: f32,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct ShroudRecord {
    pub(crate) origin: [f32; 2],
    inverse: [f32; 2],
    cells: [u32; 2],
    dim_brightness: f32,
    dim_saturation: f32,
    dim_gamma: f32,
    dark_brightness: f32,
    outside_value: f32,
    outside_fade: f32,
    values: u64,
}

const HEADER: u64 = 64;

pub(crate) struct Shroud {
    pub origin: [f32; 2],
    values: Vec<u8>,
    width: usize,
    buffers: [BufferId; 2],
    stale: [Range<usize>; 2],
}

fn widen(range: &mut Range<usize>, row: usize) {
    *range = if range.start >= range.end {
        row..row + 1
    } else {
        range.start.min(row)..range.end.max(row + 1)
    };
}

fn changed_rows(known: &mut [u8], values: &[u8], width: usize, mut changed: impl FnMut(usize)) {
    for (row, (old, new)) in known
        .chunks_exact_mut(width)
        .zip(values.chunks_exact(width))
        .enumerate()
    {
        if old != new {
            old.copy_from_slice(new);
            changed(row);
        }
    }
}

impl Shroud {
    pub fn new(gpu: &mut Gpu, desc: &ShroudDesc) -> Result<Self> {
        let [width, height] = desc.cells.map(|side| side.max(1) as usize);
        let size = HEADER + (width * height).next_multiple_of(4) as u64;
        let mut buffer = || -> Result<BufferId> {
            let buffer = gpu.create_buffer(size, BufferKind::Shared)?;
            let record = ShroudRecord {
                origin: desc.origin,
                inverse: desc.extent.map(|extent| 1.0 / extent.max(1e-3)),
                cells: [width as u32, height as u32],
                dim_brightness: desc.dim_brightness,
                dim_saturation: desc.dim_saturation,
                dim_gamma: desc.dim_gamma,
                dark_brightness: desc.dark_brightness,
                outside_value: desc.outside_value,
                outside_fade: desc.outside_fade,
                values: gpu.address(buffer)? + HEADER,
            };
            gpu.write(buffer, 0, bytes_of(&record))?;
            Ok(buffer)
        };
        Ok(Self {
            origin: desc.origin,
            buffers: [buffer()?, buffer()?],
            values: vec![0; width * height],
            width,
            stale: [0..height, 0..height],
        })
    }

    pub fn set(&mut self, values: &[u8]) {
        let [first, second] = &mut self.stale;
        changed_rows(&mut self.values, values, self.width, |row| {
            widen(first, row);
            widen(second, row);
        });
    }

    pub fn upload(&mut self, gpu: &mut Gpu) -> Result<()> {
        let slot = gpu.frame_slot();
        gpu.write(self.buffers[slot], 0, bytes_of(&self.origin))?;
        let rows = std::mem::take(&mut self.stale[slot]);
        if rows.is_empty() {
            return Ok(());
        }
        let bytes = rows.start * self.width..rows.end * self.width;
        gpu.write(
            self.buffers[slot],
            HEADER + bytes.start as u64,
            &self.values[bytes],
        )
    }

    pub fn address(&self, gpu: &Gpu) -> Result<u64> {
        gpu.address(self.buffers[gpu.frame_slot()])
    }

    pub fn release(self, gpu: &mut Gpu) -> Result<()> {
        self.buffers
            .into_iter()
            .try_for_each(|buffer| gpu.release_buffer(buffer))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_changed_rows_are_sent() {
        let mut known = vec![0u8; 12];
        let mut values = known.clone();
        (values[4], values[9]) = (7, 8);
        let mut rows = 0..0;
        changed_rows(&mut known, &values, 3, |row| widen(&mut rows, row));
        assert_eq!((rows, &known), (1..4, &values));
        let mut again = 0;
        changed_rows(&mut known, &values, 3, |_| again += 1);
        assert_eq!(again, 0);
    }
}
