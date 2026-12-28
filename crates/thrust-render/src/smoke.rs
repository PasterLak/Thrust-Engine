use crate::frame::FrameData;
use crate::live::{limit, unknown};
use crate::turns::COPIES;
use thrust_core::Result;
use thrust_core::bytemuck::{Pod, Zeroable, cast_slice};
use thrust_core::math::Vec3;
use thrust_gpu::{BufferId, BufferKind, Format, Gpu, ImageDesc, ImageId, Scope};

pub const MOST_SMOKE_BOXES: usize = 4;
pub const MOST_SMOKE_SOURCES: usize = 16;
const MOST_CELLS: u64 = 1 << 21;
const LONGEST_STEP: f32 = 1.0 / 30.0;
const LONGEST_SIDE: u32 = 256;
const GROUP: u32 = 8;
const FAINT: f32 = 0.004;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SmokeDesc {
    pub low: Vec3,
    pub cells: [u32; 3],
    pub cell: f32,
    pub color: [f32; 3],
    pub glow: f32,
    pub rise: f32,
    pub weight: f32,
    pub cooling: f32,
    pub fading: f32,
    pub burning: f32,
    pub soot: f32,
    pub wind: f32,
    pub turbulence: f32,
    pub curl: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SmokeSource {
    pub place: Vec3,
    pub radius: f32,
    pub velocity: Vec3,
    pub smoke: f32,
    pub heat: f32,
    pub fuel: f32,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct SourceRecord {
    place: Vec3,
    radius: f32,
    velocity: Vec3,
    smoke: f32,
    heat: f32,
    fuel: f32,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct SmokeRecord {
    low: Vec3,
    cell: f32,
    count: [u32; 3],
    tiles: u32,
    color: [f32; 3],
    atlas: u32,
    stream: u64,
    stream_before: u64,
    matter: u64,
    matter_before: u64,
    pressure: u64,
    gain: u64,
    walls: u64,
    sources: u64,
    source_count: u32,
    turn: u32,
    fresh: u32,
    delta: f32,
    glow: f32,
    rise: f32,
    weight: f32,
    cooling: f32,
    fading: f32,
    burning: f32,
    soot: f32,
    wind: f32,
    turbulence: f32,
    curl: f32,
}

struct Smoke {
    desc: SmokeDesc,
    streams: [BufferId; 2],
    matters: [BufferId; 2],
    pressure: BufferId,
    gain: BufferId,
    walls: BufferId,
    atlas: ImageId,
    tiles: u32,
    scope: Scope,
    sources: Vec<SourceRecord>,
    turn: u32,
    fresh: bool,
    left: f32,
}

#[derive(Default)]
pub(crate) struct Smokes {
    boxes: [Option<Smoke>; MOST_SMOKE_BOXES],
    records: Option<[BufferId; COPIES]>,
    shown: Option<u32>,
    listed: Vec<usize>,
}

const RECORD_BYTES: u64 = (MOST_SMOKE_BOXES * size_of::<SmokeRecord>()) as u64;
const SOURCE_BYTES: u64 = (MOST_SMOKE_SOURCES * size_of::<SourceRecord>()) as u64;

impl Default for SmokeDesc {
    fn default() -> Self {
        Self {
            low: Vec3::ZERO,
            cells: [64, 96, 64],
            cell: 0.08,
            color: [0.75, 0.76, 0.78],
            glow: 1.0,
            rise: 1.6,
            weight: 0.02,
            cooling: 1.6,
            fading: 0.2,
            burning: 3.5,
            soot: 0.5,
            wind: 2.0,
            turbulence: 30.0,
            curl: 9.0,
        }
    }
}

impl SmokeDesc {
    fn count(&self) -> u64 {
        self.cells.iter().map(|side| u64::from(*side)).product()
    }

    fn check(&self) -> Result<()> {
        let fits = |side: &u32| *side >= GROUP && side.is_multiple_of(GROUP) && *side <= LONGEST_SIDE;
        if !self.cells.iter().all(fits) || self.count() > MOST_CELLS || self.cell <= 0.0 {
            return Err(limit("cells of a smoke box"));
        }
        Ok(())
    }

    fn life(&self) -> f32 {
        (20.0 / FAINT).ln() / self.fading.max(0.02)
    }
}

impl Smoke {
    fn new(gpu: &mut Gpu, desc: &SmokeDesc) -> Result<Self> {
        let count = desc.count();
        let tiles = (f64::from(desc.cells[2]) * f64::from(desc.cells[1]) / f64::from(desc.cells[0]))
            .sqrt()
            .ceil() as u32;
        let make = |gpu: &mut Gpu| {
            let mut buffer = |bytes: u64| gpu.create_buffer(count * bytes, BufferKind::Device);
            let streams = [buffer(8)?, buffer(8)?];
            let matters = [buffer(8)?, buffer(8)?];
            let [pressure, gain, walls] = [buffer(4)?, buffer(4)?, buffer(4)?];
            let atlas = gpu.create_image(ImageDesc {
                width: tiles * desc.cells[0],
                height: desc.cells[2].div_ceil(tiles) * desc.cells[1],
                mips: 1,
                format: Format::Rgba16Float,
            })?;
            Ok((streams, matters, [pressure, gain, walls], atlas))
        };
        let ((streams, matters, [pressure, gain, walls], atlas), scope) = gpu.scoped(make)?;
        Ok(Self {
            desc: *desc,
            streams,
            matters,
            pressure,
            gain,
            walls,
            atlas,
            tiles,
            scope,
            sources: Vec::with_capacity(MOST_SMOKE_SOURCES),
            turn: 0,
            fresh: true,
            left: 0.0,
        })
    }

    fn record(&self, gpu: &Gpu, sources: u64, delta: f32) -> Result<SmokeRecord> {
        let (now, before) = ((self.turn & 1) as usize, (self.turn & 1 ^ 1) as usize);
        let desc = &self.desc;
        Ok(SmokeRecord {
            low: desc.low,
            cell: desc.cell,
            count: desc.cells,
            tiles: self.tiles,
            color: desc.color,
            atlas: self.atlas.slot(),
            stream: gpu.address(self.streams[now])?,
            stream_before: gpu.address(self.streams[before])?,
            matter: gpu.address(self.matters[now])?,
            matter_before: gpu.address(self.matters[before])?,
            pressure: gpu.address(self.pressure)?,
            gain: gpu.address(self.gain)?,
            walls: gpu.address(self.walls)?,
            sources,
            source_count: self.sources.len() as u32,
            turn: self.turn,
            fresh: u32::from(self.fresh),
            delta: delta.clamp(0.0, LONGEST_STEP),
            glow: desc.glow,
            rise: desc.rise,
            weight: desc.weight,
            cooling: desc.cooling,
            fading: desc.fading,
            burning: desc.burning,
            soot: desc.soot,
            wind: desc.wind,
            turbulence: desc.turbulence,
            curl: desc.curl,
        })
    }
}

impl Smokes {
    pub fn add(&mut self, gpu: &mut Gpu, desc: &SmokeDesc) -> Result<usize> {
        desc.check()?;
        let free = self.boxes.iter().position(Option::is_none);
        let index = free.ok_or_else(|| limit("smoke boxes"))?;
        if self.records.is_none() {
            let bytes = RECORD_BYTES + SOURCE_BYTES * MOST_SMOKE_BOXES as u64;
            self.records = Some([
                gpu.create_buffer(bytes, BufferKind::Shared)?,
                gpu.create_buffer(bytes, BufferKind::Shared)?,
            ]);
            self.listed.reserve(MOST_SMOKE_BOXES);
        }
        self.boxes[index] = Some(Smoke::new(gpu, desc)?);
        Ok(index)
    }

    pub fn remove(&mut self, gpu: &mut Gpu, index: usize) -> Result<()> {
        let smoke = self.boxes.get_mut(index).and_then(Option::take);
        self.listed.clear();
        gpu.release_scope(smoke.ok_or_else(|| unknown("smoke box"))?.scope)
    }

    pub fn feed(&mut self, index: usize, sources: &[SmokeSource]) -> Result<()> {
        let smoke = self.boxes.get_mut(index).and_then(Option::as_mut);
        let smoke = smoke.ok_or_else(|| unknown("smoke box"))?;
        if sources.len() > MOST_SMOKE_SOURCES {
            return Err(limit("sources of smoke"));
        }
        smoke.sources.clear();
        smoke.sources.extend(sources.iter().map(|source| SourceRecord {
            place: source.place,
            radius: source.radius.max(1e-3),
            velocity: source.velocity,
            smoke: source.smoke,
            heat: source.heat,
            fuel: source.fuel,
        }));
        Ok(())
    }

    pub fn shift(&mut self, way: Vec3) {
        for smoke in self.boxes.iter_mut().flatten() {
            smoke.desc.low -= way;
            smoke.sources.iter_mut().for_each(|source| source.place -= way);
        }
    }

    pub fn apply(&mut self, gpu: &mut Gpu, data: &mut FrameData) -> Result<()> {
        let Some(records) = self.records else {
            return Ok(());
        };
        let buffer = records[gpu.frame_slot()];
        let address = gpu.address(buffer)?;
        if self.shown != Some(data.index) {
            self.shown = Some(data.index);
            self.step(gpu, buffer, address, data)?;
        }
        data.smoke = address;
        data.smoke_count = self.listed.len() as u32;
        Ok(())
    }

    fn step(&mut self, gpu: &mut Gpu, buffer: BufferId, address: u64, data: &FrameData) -> Result<()> {
        self.listed.clear();
        for (index, smoke) in self.boxes.iter_mut().enumerate() {
            let Some(smoke) = smoke else { continue };
            if smoke.sources.is_empty() {
                smoke.left -= data.delta.clamp(0.0, LONGEST_STEP);
            } else {
                smoke.fresh |= smoke.left <= 0.0;
                smoke.left = smoke.desc.life();
            }
            if smoke.left <= 0.0 {
                continue;
            }
            smoke.turn = smoke.turn.wrapping_add(1);
            let place = self.listed.len() as u64;
            let sources = RECORD_BYTES + place * SOURCE_BYTES;
            let record = smoke.record(gpu, address + sources, data.delta)?;
            smoke.fresh = false;
            gpu.write(
                buffer,
                place * size_of::<SmokeRecord>() as u64,
                cast_slice(&[record]),
            )?;
            if !smoke.sources.is_empty() {
                gpu.write(buffer, sources, cast_slice(&smoke.sources))?;
            }
            self.listed.push(index);
        }
        Ok(())
    }

    pub fn groups(&self, listed: usize) -> [u32; 2] {
        let cells = self
            .listed
            .get(listed)
            .and_then(|index| self.boxes[*index].as_ref());
        cells.map_or([0; 2], |smoke| {
            let [x, y, z] = smoke.desc.cells;
            [x / GROUP, y * z / GROUP]
        })
    }

    pub fn count(&self) -> usize {
        self.listed.len()
    }

    pub fn used(&self, listed: usize) -> Option<(ImageId, [BufferId; 7])> {
        let smoke = self.boxes[*self.listed.get(listed)?].as_ref()?;
        let [a, b] = smoke.streams;
        let [c, d] = smoke.matters;
        Some((smoke.atlas, [a, b, c, d, smoke.pressure, smoke.gain, smoke.walls]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_have_whole_groups_and_a_limit() {
        let with = |cells| SmokeDesc {
            cells,
            ..SmokeDesc::default()
        };
        assert!(with([64, 96, 64]).check().is_ok());
        for wrong in [[60, 64, 64], [0, 64, 64], [256, 256, 256], [512, 8, 8]] {
            assert!(with(wrong).check().is_err());
        }
    }

    #[test]
    fn slow_fading_smoke_lives_longer() {
        let with = |fading| SmokeDesc {
            fading,
            ..SmokeDesc::default()
        };
        assert!(with(0.1).life() > with(0.5).life());
        assert!(with(0.0).life().is_finite());
    }
}
