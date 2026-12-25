use crate::frame::FrameData;
use thrust_core::Result;
use thrust_core::bytemuck::{Pod, Zeroable, cast_slice};
use thrust_core::math::{Vec2, Vec3};
use thrust_gpu::{BufferId, BufferKind, Format, Gpu, ImageDesc, ImageId};

pub(crate) const SIDE: u32 = 512;
const CELL: f32 = 0.1;
const HALF: f32 = SIDE as f32 * CELL * 0.5;
const AHEAD: f32 = 10.0;
const NOWHERE: Vec2 = Vec2::splat(1e6);
const LONGEST_MOVE: f32 = 1.5;
const FADING_SECONDS: f32 = 12.0;
pub(crate) const NO_RIPPLES: u32 = u32::MAX;
pub const MOST_STIRRERS: usize = 64;
const MOST_WATCHED: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stirrer {
    pub place: Vec3,
    pub radius: f32,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct StirrerRecord {
    place: Vec3,
    radius: f32,
    earlier: Vec3,
    padding: f32,
}

pub(crate) struct Ripples {
    images: [ImageId; 2],
    buffers: [BufferId; 2],
    pub(crate) stirrers: Vec<Stirrer>,
    pub(crate) earlier: Vec<Stirrer>,
    records: Vec<StirrerRecord>,
    pub(crate) center: Vec2,
    pub(crate) before: Vec2,
    fades_at: f32,
    turn: usize,
}

impl Ripples {
    pub fn new(gpu: &mut Gpu) -> Result<Self> {
        let bytes = (MOST_STIRRERS * size_of::<StirrerRecord>()) as u64;
        let mut image = || {
            gpu.create_image(ImageDesc {
                width: SIDE,
                height: SIDE,
                mips: 1,
                format: Format::Rgba16Float,
            })
        };
        Ok(Self {
            images: [image()?, image()?],
            buffers: [
                gpu.create_buffer(bytes, BufferKind::Upload)?,
                gpu.create_buffer(bytes, BufferKind::Upload)?,
            ],
            stirrers: Vec::with_capacity(MOST_WATCHED),
            earlier: Vec::with_capacity(MOST_WATCHED),
            records: Vec::with_capacity(MOST_STIRRERS),
            center: NOWHERE,
            before: NOWHERE,
            fades_at: f32::MIN,
            turn: 0,
        })
    }

    pub fn set(&mut self, stirrers: impl Iterator<Item = Stirrer>) {
        self.stirrers.clear();
        self.stirrers.extend(stirrers.take(MOST_WATCHED));
    }

    pub fn prepare(&mut self, gpu: &mut Gpu, eye: Vec3, forward: Vec3, time: f32) -> Result<()> {
        let looking = Vec2::new(forward.x, forward.z).normalize_or_zero();
        let wanted = Vec2::new(eye.x, eye.z) + looking * AHEAD;
        let center = (wanted / CELL).round() * CELL;
        gather(&self.stirrers, &self.earlier, center, &mut self.records);
        std::mem::swap(&mut self.stirrers, &mut self.earlier);
        self.stirrers.clear();
        self.stirrers.extend_from_slice(&self.earlier);
        if time < self.fades_at - FADING_SECONDS {
            self.fades_at = f32::MIN;
        }
        if !self.records.is_empty() {
            self.fades_at = time + FADING_SECONDS;
        }
        if time >= self.fades_at {
            (self.center, self.before) = (NOWHERE, NOWHERE);
            return Ok(());
        }
        self.before = self.center;
        self.center = center;
        self.turn ^= 1;
        if self.records.is_empty() {
            return Ok(());
        }
        gpu.write(self.buffers[gpu.frame_slot()], 0, cast_slice(&self.records))
    }

    pub fn images(&self) -> [ImageId; 2] {
        [self.images[self.turn], self.images[self.turn ^ 1]]
    }

    pub fn awake(&self) -> bool {
        self.center != NOWHERE
    }

    pub fn apply(&self, gpu: &Gpu, data: &mut FrameData) -> Result<()> {
        if !self.awake() {
            return Ok(());
        }
        data.ripples = self.images().map(ImageId::slot);
        data.ripple_center = self.center;
        data.ripple_before = self.before;
        data.stirrers = gpu.address(self.buffers[gpu.frame_slot()])?;
        data.stirrer_count = self.records.len() as u32;
        Ok(())
    }
}

fn gather(now: &[Stirrer], earlier: &[Stirrer], center: Vec2, records: &mut Vec<StirrerRecord>) {
    records.clear();
    let near = |stirrer: &Stirrer| {
        let away = (Vec2::new(stirrer.place.x, stirrer.place.z) - center).abs();
        stirrer.radius > 0.0 && away.max_element() < HALF + stirrer.radius
    };
    records.extend(
        now.iter()
            .enumerate()
            .filter(|(_, stirrer)| near(stirrer))
            .map(|(index, stirrer)| {
                let from = earlier
                    .get(index)
                    .filter(|_| now.len() == earlier.len())
                    .map_or(stirrer.place, |old| old.place);
                let jumped = from.distance(stirrer.place) > LONGEST_MOVE;
                StirrerRecord {
                    place: stirrer.place,
                    radius: stirrer.radius,
                    earlier: if jumped { stirrer.place } else { from },
                    padding: 0.0,
                }
            })
            .take(MOST_STIRRERS),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32) -> Stirrer {
        Stirrer {
            place: Vec3::new(x, 0.0, 0.0),
            radius: 0.5,
        }
    }

    fn moved(now: &[Stirrer], earlier: &[Stirrer]) -> Vec<f32> {
        let mut records = Vec::new();
        gather(now, earlier, Vec2::ZERO, &mut records);
        records
            .iter()
            .map(|record| record.place.x - record.earlier.x)
            .collect()
    }

    #[test]
    fn a_move_is_kept_and_a_jump_is_not() {
        assert_eq!(moved(&[at(1.0)], &[at(0.5)]), [0.5]);
        assert_eq!(moved(&[at(9.0)], &[at(0.5)]), [0.0]);
        assert_eq!(moved(&[at(1.0), at(2.0)], &[at(0.5)]), [0.0, 0.0]);
    }

    #[test]
    fn far_stirrers_are_left_out() {
        assert_eq!(moved(&[at(HALF + 3.0), at(1.0)], &[]).len(), 1);
    }
}
