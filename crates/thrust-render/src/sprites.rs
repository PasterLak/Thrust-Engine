use crate::frame::PushData;
use thrust_core::bytemuck::{self, Pod, Zeroable, bytes_of};
use thrust_core::{Error, Result};
use thrust_gpu::{BufferId, BufferKind, Format, Gpu, ImageDesc, Scope};

const COPIES: usize = 2;
const HEADER: u64 = 32;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u32)]
pub enum SpriteShape {
    Glow = 0,
    Smoke = 1,
    Streak = 2,
    Fire = 3,
    Chip = 4,
    Flare = 5,
    Scorch = 6,
    Crater = 7,
    Burn = 8,
    Lamp = 9,
}

#[derive(Clone, Copy, PartialEq, Debug, Pod, Zeroable)]
#[repr(C)]
pub struct WorldSprite {
    pub position: [f32; 3],
    pub size: f32,
    pub color: [f32; 3],
    pub opacity: f32,
    pub axis: [f32; 4],
    pub shape: u32,
    pub seed: f32,
    pub age: f32,
    pub heat: f32,
}

pub struct SpritesDesc<'a> {
    pub limit: usize,
    pub noise_side: u32,
    pub noise: &'a [u8],
    pub glow: f32,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct SpritesRecord {
    list: u64,
    noise: u32,
    glow: f32,
    haze: f32,
    padding: [u32; 3],
}

#[derive(Clone, Copy)]
pub(crate) struct Layer {
    pub push: PushData,
    pub count: u32,
    pub covers: bool,
}

pub struct Sprites {
    pub(crate) scope: Scope,
    list: Vec<WorldSprite>,
    limit: usize,
    flat: usize,
    dropped: usize,
    glow: f32,
    haze: f32,
    noise: u32,
    buffers: [BufferId; COPIES],
}

fn with_mips(side: usize, noise: &[u8]) -> (u32, Vec<u8>) {
    let mut chain = noise.to_vec();
    let (mut side, mut start, mut mips) = (side, 0, 1);
    while side > 1 {
        let half = side / 2;
        let level = chain[start..].to_vec();
        start = chain.len();
        for y in 0..half {
            for x in 0..half {
                for channel in 0..4 {
                    let at = |dx, dy| u32::from(level[((y * 2 + dy) * side + x * 2 + dx) * 4 + channel]);
                    chain.push(((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8);
                }
            }
        }
        side = half;
        mips += 1;
    }
    (mips, chain)
}

impl Sprites {
    pub(crate) fn new(gpu: &mut Gpu, desc: &SpritesDesc<'_>) -> Result<Self> {
        let side = desc.noise_side as usize;
        if desc.limit == 0 || !side.is_power_of_two() || desc.noise.len() != side * side * 4 {
            return Err(Error::new(
                "render.sprites",
                "a limit and square noise with a power of two as side are needed",
            ));
        }
        let (mips, chain) = with_mips(side, desc.noise);
        let noise = gpu.upload(|gpu, uploader| {
            uploader.image(
                gpu,
                ImageDesc {
                    width: desc.noise_side,
                    height: desc.noise_side,
                    mips,
                    format: Format::Rgba8Unorm,
                },
                &chain,
            )
        })?;
        let bytes = HEADER + (desc.limit * size_of::<WorldSprite>()) as u64;
        Ok(Self {
            scope: Scope::default(),
            list: Vec::with_capacity(desc.limit),
            limit: desc.limit,
            flat: 0,
            dropped: 0,
            glow: desc.glow,
            haze: 1.0,
            noise: noise.slot(),
            buffers: [
                gpu.create_buffer(bytes, BufferKind::Shared)?,
                gpu.create_buffer(bytes, BufferKind::Shared)?,
            ],
        })
    }

    pub fn clear(&mut self) {
        self.list.clear();
        self.flat = 0;
        self.dropped = 0;
    }

    pub fn push(&mut self, sprite: WorldSprite) {
        if self.list.len() < self.limit {
            self.list.push(sprite);
        } else {
            self.dropped += 1;
        }
    }

    pub fn end_flat(&mut self) {
        self.flat = self.list.len();
    }

    pub fn thin(&mut self, opacity: f32) {
        self.haze = opacity;
    }

    pub fn list(&self) -> &[WorldSprite] {
        &self.list
    }

    pub fn dropped(&self) -> usize {
        self.dropped
    }

    pub(crate) fn upload(&mut self, gpu: &mut Gpu) -> Result<()> {
        if self.list.is_empty() {
            return Ok(());
        }
        let buffer = self.buffers[gpu.frame_slot()];
        let record = SpritesRecord {
            list: gpu.address(buffer)? + HEADER,
            noise: self.noise,
            glow: self.glow,
            haze: self.haze,
            padding: [0; 3],
        };
        gpu.write(buffer, 0, bytes_of(&record))?;
        gpu.write(buffer, HEADER, bytemuck::cast_slice(&self.list))
    }

    pub(crate) fn address(&self, gpu: &Gpu) -> Result<u64> {
        gpu.address(self.buffers[gpu.frame_slot()])
    }

    pub(crate) fn layers(&self, frame: u64) -> [Option<(&'static str, Layer)>; 2] {
        let layer = |name, first: usize, last: usize, covers| {
            (last > first).then(|| {
                let push = PushData {
                    frame,
                    source: first as u32,
                    ..PushData::zeroed()
                };
                let count = (last - first) as u32;
                (name, Layer { push, count, covers })
            })
        };
        [
            layer("stains", 0, self.flat, false),
            layer("sprites", self.flat, self.list.len(), true),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_have_the_size_of_the_shader() {
        assert_eq!(size_of::<WorldSprite>(), 64);
        assert_eq!(size_of::<SpritesRecord>() as u64, HEADER);
    }

    #[test]
    fn noise_gets_smaller_levels_to_one_texel() {
        let mut noise = vec![0; 4 * 4 * 4];
        noise[0] = 160;
        let (mips, chain) = with_mips(4, &noise);
        assert_eq!((mips, chain.len()), (3, (16 + 4 + 1) * 4));
        assert_eq!((chain[64], chain[80]), (40, 10));
    }
}
