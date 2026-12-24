use crate::renderer::Camera;
use thrust_core::Result;
use thrust_core::bytemuck::cast_slice;
use thrust_core::math::{Vec2, vec2};
use thrust_gpu::{BufferId, BufferKind, Gpu};

const SIDE: usize = 64;
const WORDS: usize = SIDE * SIDE / 32;
const MARGIN: f32 = 1.5 / SIDE as f32;

#[derive(Default)]
pub(crate) struct Hidden {
    eyes: [Option<Corners>; 2],
}

struct Corners {
    outline: Vec<Vec2>,
    lens: Option<[[f32; 2]; 2]>,
    buffer: BufferId,
}

impl Hidden {
    pub fn set(&mut self, gpu: &mut Gpu, eye: usize, outline: &[Vec2]) -> Result<()> {
        let old = self.eyes[eye].take();
        if outline.len() < 3 {
            return old.map_or(Ok(()), |old| gpu.release_buffer(old.buffer));
        }
        let buffer = match old {
            Some(old) => old.buffer,
            None => gpu.create_buffer(WORDS as u64 * 4, BufferKind::Upload)?,
        };
        self.eyes[eye] = Some(Corners {
            outline: outline.to_vec(),
            lens: None,
            buffer,
        });
        Ok(())
    }

    pub fn address(&mut self, gpu: &mut Gpu, camera: &Camera) -> Result<u64> {
        let Some(corners) = (camera.order as usize)
            .checked_sub(1)
            .and_then(|eye| self.eyes[eye].as_mut())
        else {
            return Ok(0);
        };
        let lens = [camera.center, camera.half];
        if corners.lens != Some(lens) {
            let bits = cells(&corners.outline, lens);
            gpu.wait_idle()?;
            gpu.write(corners.buffer, 0, cast_slice(&bits))?;
            corners.lens = Some(lens);
        }
        gpu.address(corners.buffer)
    }
}

fn cells(outline: &[Vec2], [center, half]: [[f32; 2]; 2]) -> [u32; WORDS] {
    let place = |point: &Vec2| {
        vec2(
            (point.x - center[0]) / half[0] * 0.5 + 0.5,
            0.5 - (point.y - center[1]) / half[1] * 0.5,
        )
    };
    let corners: Vec<Vec2> = outline.iter().map(place).collect();
    let mut bits = [0; WORDS];
    for index in 0..SIDE * SIDE {
        let middle = (vec2((index % SIDE) as f32, (index / SIDE) as f32) + 0.5) / SIDE as f32;
        if !near(&corners, middle) {
            bits[index / 32] |= 1 << (index % 32);
        }
    }
    bits
}

fn near(corners: &[Vec2], point: Vec2) -> bool {
    let mut inside = false;
    for (index, a) in corners.iter().enumerate() {
        let b = corners[(index + 1) % corners.len()];
        let along = b - *a;
        let share = ((point - *a).dot(along) / along.length_squared().max(1e-12)).clamp(0.0, 1.0);
        if point.distance(*a + along * share) < MARGIN {
            return true;
        }
        if (a.y > point.y) != (b.y > point.y) && point.x < a.x + along.x * (point.y - a.y) / along.y {
            inside = !inside;
        }
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_cells_outside_the_lens_are_hidden() {
        let circle: Vec<Vec2> = (0..48)
            .map(|step| Vec2::from_angle(step as f32 / 48.0 * std::f32::consts::TAU))
            .collect();
        let bits = cells(&circle, [[0.0; 2], [1.0; 2]]);
        let hidden = |x: usize, y: usize| bits[(y * SIDE + x) / 32] >> (x % 32) & 1 != 0;
        assert!(hidden(0, 0) && hidden(63, 0) && hidden(0, 63) && hidden(63, 63));
        assert!(!hidden(32, 0) && !hidden(0, 32) && !hidden(32, 32) && !hidden(63, 31));
        let count: u32 = bits.iter().map(|word| word.count_ones()).sum();
        let share = count as f32 / (SIDE * SIDE) as f32;
        assert!((0.12..0.2146).contains(&share), "{share}");
        let shifted = cells(&circle, [[0.5, 0.0], [1.0; 2]]);
        assert!(shifted[SIDE / 2 * SIDE / 32 + 1] >> 31 != 0);
    }
}
