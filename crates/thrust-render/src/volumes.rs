use crate::frame::FrameData;
use crate::smoke::Smokes;
use crate::turns::COPIES;
use thrust_core::Result;
use thrust_core::bytemuck::{Pod, Zeroable, cast_slice};
use thrust_core::math::{Vec2, Vec3};
use thrust_gpu::{BufferId, BufferKind, Gpu};

const MOST_VISIBLE: usize = 64;
const BYTES: u64 = (MOST_VISIBLE * size_of::<VolumeRecord>()) as u64;
const FARTHEST_RADII: f32 = 200.0;
const NARROWEST_END: f32 = 0.05;
const DETAIL_RADIUS: f32 = 2.15;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VolumeMedium {
    pub color: [f32; 3],
    pub density: f32,
    pub glow: [f32; 3],
    pub flame: f32,
    pub puffs: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VolumeEmitter {
    pub position: [f32; 3],
    pub direction: [f32; 3],
    pub reach: f32,
    pub radius: f32,
    pub spread: f32,
    pub speed: f32,
    pub drift: f32,
    pub seed: f32,
    pub medium: VolumeMedium,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct VolumeRecord {
    position: Vec3,
    reach: f32,
    axis: Vec3,
    radius: f32,
    low: Vec3,
    spread: f32,
    high: Vec3,
    drift: f32,
    color: Vec3,
    density: f32,
    glow: Vec3,
    speed: f32,
    seed: f32,
    detail: f32,
    light_step: f32,
    flame: f32,
    puffs: f32,
}

pub(crate) struct Volumes {
    pub(crate) emitters: Vec<VolumeEmitter>,
    nearest: Vec<(bool, f32, u32)>,
    records: Vec<VolumeRecord>,
    pub buffers: [BufferId; COPIES],
    pub smokes: Smokes,
}

impl Default for VolumeMedium {
    fn default() -> Self {
        Self {
            color: [0.8, 0.82, 0.86],
            density: 1.0,
            glow: [0.0; 3],
            flame: 0.0,
            puffs: 0.0,
        }
    }
}

impl Default for VolumeEmitter {
    fn default() -> Self {
        Self {
            position: [0.0; 3],
            direction: [0.0, 1.0, 0.0],
            reach: 13.0,
            radius: 0.2,
            spread: 0.15,
            speed: 1.15,
            drift: 1.0,
            seed: 0.0,
            medium: VolumeMedium::default(),
        }
    }
}

fn record(emitter: &VolumeEmitter, wind: f32, heading: Vec2) -> VolumeRecord {
    let axis = Vec3::from(emitter.direction).normalize_or(Vec3::Y);
    let position = Vec3::from(emitter.position);
    let reach = emitter.reach;
    let radius = emitter.radius.max(1e-3);
    let end = (radius + emitter.spread * reach).max(radius * NARROWEST_END);
    let widest = radius.max(end);
    let spread = (end - radius) / reach.max(1e-3);
    let lean = emitter.drift * (0.1 + wind) * (reach * 0.55 + reach * reach * 0.1);
    let end = axis * reach + Vec3::new(heading.x, 0.0, heading.y) * lean;
    let sway = Vec3::new(1.0, 0.0, 1.0) * (0.1 * reach * emitter.drift);
    let margin = Vec3::splat(widest * 1.31) + sway;
    VolumeRecord {
        position,
        reach,
        axis,
        radius,
        low: position + end.min(Vec3::ZERO) - margin,
        spread,
        high: position + end.max(Vec3::ZERO) + margin,
        drift: emitter.drift,
        color: emitter.medium.color.into(),
        density: emitter.medium.density,
        glow: emitter.medium.glow.into(),
        speed: emitter.speed,
        seed: emitter.seed,
        detail: DETAIL_RADIUS / widest,
        light_step: widest * 0.256,
        flame: emitter.medium.flame,
        puffs: emitter.medium.puffs,
    }
}

fn distance_seen(record: &VolumeRecord, data: &FrameData) -> Option<(bool, f32)> {
    let center = (record.low + record.high) * 0.5 - data.eye;
    let radius = record.low.distance(record.high) * 0.5;
    let ahead = center.dot(data.forward);
    let [across, down] = data.widest();
    let outside = |side: Vec3, tan: f32| {
        if data.parallel != 0 {
            return center.dot(side).abs() > tan + radius;
        }
        let shift = data.axis.dot(side);
        let widest = tan + shift.abs();
        (center.dot(side) - ahead * shift).abs() > ahead * tan + radius * (1.0 + widest * widest).sqrt()
    };
    let widest = record.radius.max(record.radius + record.spread * record.reach);
    let aside = ahead < -radius || outside(data.right, across) || outside(data.up, down);
    let missing =
        record.reach <= 0.0 || record.density <= 0.0 || center.length() - radius > widest * FARTHEST_RADII;
    let middle = record.position + record.axis * record.reach * 0.5;
    (!missing).then(|| (aside, middle.distance(data.eye)))
}

fn choose(
    emitters: &[VolumeEmitter],
    data: &FrameData,
    nearest: &mut Vec<(bool, f32, u32)>,
    records: &mut Vec<VolumeRecord>,
) -> usize {
    let build = |emitter| record(emitter, data.wind, data.wind_heading.into());
    nearest.clear();
    nearest.extend(emitters.iter().enumerate().filter_map(|(index, emitter)| {
        distance_seen(&build(emitter), data).map(|(aside, distance)| (aside, distance, index as u32))
    }));
    nearest.sort_unstable_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)));
    nearest.truncate(MOST_VISIBLE);
    records.clear();
    records.extend(
        nearest
            .iter()
            .map(|(.., index)| build(&emitters[*index as usize])),
    );
    nearest.iter().filter(|(aside, ..)| !aside).count()
}

impl Volumes {
    pub fn new(gpu: &mut Gpu) -> Result<Self> {
        let size = BYTES;
        Ok(Self {
            emitters: Vec::new(),
            nearest: Vec::new(),
            records: Vec::with_capacity(MOST_VISIBLE),
            buffers: [
                gpu.create_buffer(size, BufferKind::Shared)?,
                gpu.create_buffer(size, BufferKind::Shared)?,
            ],
            smokes: Smokes::default(),
        })
    }

    pub fn bytes(&self) -> u64 {
        BYTES
    }

    pub fn set(&mut self, emitters: &[VolumeEmitter]) {
        self.emitters.clear();
        self.emitters.extend_from_slice(emitters);
        self.nearest.clear();
        self.nearest.reserve(emitters.len());
    }

    pub fn apply(&mut self, gpu: &mut Gpu, data: &mut FrameData) -> Result<()> {
        let visible = choose(&self.emitters, data, &mut self.nearest, &mut self.records);
        let buffer = self.buffers[gpu.frame_slot()];
        self.smokes.apply(gpu, data)?;
        data.volumes = gpu.address(buffer)?;
        data.volume_count = visible as u32;
        data.plume_count = self.records.len() as u32;
        if self.records.is_empty() {
            return Ok(());
        }
        gpu.write(buffer, 0, cast_slice(&self.records))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn looking_ahead() -> FrameData {
        FrameData {
            forward: Vec3::Z,
            right: Vec3::X,
            up: Vec3::Y,
            tan_x: 1.0,
            tan_y: 0.6,
            wind_heading: [1.0, 0.0],
            ..FrameData::zeroed()
        }
    }

    fn at(x: f32, z: f32) -> VolumeEmitter {
        VolumeEmitter {
            position: [x, 0.0, z],
            seed: z,
            ..VolumeEmitter::default()
        }
    }

    fn chosen(emitters: &[VolumeEmitter]) -> Vec<f32> {
        let (mut nearest, mut records) = (Vec::new(), Vec::new());
        let visible = choose(emitters, &looking_ahead(), &mut nearest, &mut records);
        records[..visible].iter().map(|record| record.seed).collect()
    }

    #[test]
    fn only_visible_emitters_are_kept_and_the_nearest_comes_first() {
        let emitters = [
            at(0.0, 90.0),
            at(0.0, -60.0),
            at(500.0, 50.0),
            at(5.0, 40.0),
            at(0.0, 5000.0),
        ];
        assert_eq!(chosen(&emitters), [40.0, 90.0]);
    }

    #[test]
    fn emitters_out_of_view_follow_the_visible_ones() {
        let emitters = [at(0.0, -20.0), at(0.0, 90.0)];
        let (mut nearest, mut records) = (Vec::new(), Vec::new());
        let visible = choose(&emitters, &looking_ahead(), &mut nearest, &mut records);
        assert_eq!((visible, records.len()), (1, 2));
        assert_eq!((records[0].seed, records[1].seed), (90.0, -20.0));
    }

    #[test]
    fn a_crowd_keeps_the_nearest() {
        let emitters: Vec<_> = (0..200).map(|index| at(0.0, 230.0 - index as f32)).collect();
        let kept = chosen(&emitters);
        assert_eq!(kept.len(), MOST_VISIBLE);
        assert_eq!(kept[0], 31.0);
        assert!(kept.is_sorted());
    }

    #[test]
    fn an_emitter_around_the_eye_is_visible() {
        assert_eq!(chosen(&[at(0.0, 0.0)]).len(), 1);
    }

    #[test]
    fn a_narrowing_plume_keeps_a_width_and_its_wide_start_in_bounds() {
        let flame = VolumeEmitter {
            radius: 1.0,
            spread: -2.0,
            reach: 3.0,
            ..at(0.0, 0.0)
        };
        let built = record(&flame, 0.0, Vec2::X);
        assert!(built.radius + built.spread * built.reach > 0.0);
        assert!(built.low.x < -1.0 && built.high.x > 1.0);
    }

    #[test]
    fn bounds_follow_the_direction() {
        let down = VolumeEmitter {
            direction: [0.0, -2.0, 0.0],
            ..at(0.0, 0.0)
        };
        let built = record(&down, 0.0, Vec2::X);
        assert!(built.low.y < -down.reach && built.high.y < 4.0);
    }
}
