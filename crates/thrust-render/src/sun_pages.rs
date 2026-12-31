use crate::frame::FrameData;
use thrust_core::Result;
use thrust_core::bytemuck::{Pod, Zeroable, bytes_of};
use thrust_core::math::{DVec3, IVec2, Vec2, Vec3};
use thrust_gpu::{BufferId, BufferKind, Format, Gpu, ImageDesc, ImageId};

const LEVELS: usize = 8;
const SIDE: usize = 64;
const ENTRIES: u64 = (LEVELS * SIDE * SIDE) as u64;
const PAGES: u32 = 768;
const PAGE_TEXELS: u32 = 128;
const GRID: [u32; 2] = [32, 24];
pub(crate) const ATLAS: [u32; 2] = [GRID[0] * PAGE_TEXELS, GRID[1] * PAGE_TEXELS];
const DRAWS: usize = 3;
const ROW: u32 = 256;
const LIMIT: u32 = 1 << 19;
const CANDIDATES: u32 = 1 << 18;
const ITEM_BYTES: u64 = 8;
const PAGE_BYTES: u64 = 12;
const POSE_BYTES: u64 = 36;
const FEWEST_POSES: u32 = 4096;
const PERIODS: [u32; LEVELS] = [1, 1, 1, 2, 2, 4, 8, 8];
const TURNS: [u32; LEVELS] = [0, 0, 0, 0, 1, 1, 3, 7];
const PACES: [f32; LEVELS] = [
    1.0 / 120.0,
    1.0 / 120.0,
    1.0 / 120.0,
    1.0 / 60.0,
    1.0 / 60.0,
    1.0 / 30.0,
    1.0 / 10.0,
    1.0 / 10.0,
];
const SLOW_FRAME: f32 = 0.02;
const HALF_DEPTH: f64 = 4096.0;
const DEPTH_DRIFT: f64 = 1024.0;
const LIGHT_DRIFT: f32 = 0.0008;
const KEPT: u32 = 0;
const STALE: u32 = 1;
const EMPTY: u32 = 2;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct SunHead {
    groups: [u32; 4],
    draws: [[u32; 3]; DRAWS],
    drawn: [u32; 2],
    dirty: u32,
    axes: [[f32; 4]; 3],
    offsets: [Vec2; LEVELS],
    first: [IVec2; LEVELS],
    pixel: f32,
    atlas: u32,
    turn: u32,
    due: u32,
    reset: u32,
    levels: u32,
    wanted: u32,
    asked: u32,
    spare: u32,
    resting: u32,
    candidate_count: u32,
    candidate_limit: u32,
    limit: u32,
    padding: u32,
    entries: u64,
    seen: u64,
    pages: u64,
    asks: u64,
    spares: u64,
    rested: u64,
    drawing: u64,
    coarser: u64,
    waiting: u64,
    candidates: u64,
    items: u64,
    poses: u64,
    rows: [[u32; 2]; LEVELS * SIDE],
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Basis {
    right: Vec3,
    up: Vec3,
    light: Vec3,
    depth: f64,
}

pub(crate) struct SunPages {
    pub work: BufferId,
    pub atlas: ImageId,
    pub poses: BufferId,
    posed: u32,
    head: Box<SunHead>,
    basis: Option<Basis>,
    waited: [f32; LEVELS],
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum PageStep {
    Keep,
    Rest,
    Give,
    Move,
    Choose,
}

impl PageStep {
    pub const ALL: [Self; 5] = [Self::Keep, Self::Rest, Self::Give, Self::Move, Self::Choose];

    pub fn groups(self, instances: u32) -> u32 {
        let count = match self {
            Self::Keep => ENTRIES as u32,
            Self::Rest | Self::Give | Self::Choose => PAGES,
            Self::Move => instances,
        };
        count.div_ceil(64)
    }
}

fn look_along(light: Vec3, eye: DVec3) -> Basis {
    let level = if light.y.abs() > 0.99 { Vec3::X } else { Vec3::Y };
    let right = level.cross(light).normalize();
    Basis {
        right,
        up: light.cross(right),
        light,
        depth: eye.dot(light.as_dvec3()),
    }
}

fn place_level(level: usize, anchor: [f64; 2], eye: [f64; 2]) -> (IVec2, Vec2) {
    let size = f64::from(1u32 << level);
    let first = eye.map(|along| (along / size).floor() - (SIDE / 2) as f64);
    let offset = [0, 1].map(|axis| (anchor[axis] / size - first[axis]) as f32);
    (
        IVec2::from_array(first.map(|cell| cell as i32)),
        Vec2::from_array(offset),
    )
}

fn poses(gpu: &mut Gpu, count: u32) -> Result<BufferId> {
    gpu.create_buffer(u64::from(count) * POSE_BYTES, BufferKind::Device)
}

impl SunPages {
    pub fn new(gpu: &mut Gpu) -> Result<Self> {
        let head = size_of::<SunHead>() as u64;
        let list = u64::from(PAGES) * 4;
        let sizes = [
            head,
            u64::from(CANDIDATES) * ITEM_BYTES,
            u64::from(LIMIT) * ITEM_BYTES,
            ENTRIES * 4,
            ENTRIES * 4,
            u64::from(PAGES) * PAGE_BYTES,
            list,
            list,
            list,
            list,
            8,
            8,
        ];
        let work = gpu.create_buffer(sizes.iter().sum(), BufferKind::Device)?;
        let atlas = gpu.create_image(ImageDesc {
            width: ATLAS[0],
            height: ATLAS[1],
            mips: 1,
            format: Format::Depth32Float,
        })?;
        let mut place = gpu.address(work)?;
        let [
            _,
            candidates,
            items,
            entries,
            seen,
            pages,
            asks,
            spares,
            rested,
            drawing,
            coarser,
            waiting,
        ] = sizes.map(|size| {
            place += size;
            place - size
        });
        let mut head = Box::new(SunHead::zeroed());
        *head = SunHead {
            groups: [0, 1, 1, 0],
            draws: [[0, 1, 1], [ROW, 0, 1], [ROW, 0, 1]],
            atlas: atlas.slot(),
            candidate_limit: CANDIDATES,
            limit: LIMIT,
            entries,
            seen,
            pages,
            asks,
            spares,
            rested,
            drawing,
            coarser,
            waiting,
            candidates,
            items,
            ..*head
        };
        let mut made = Self {
            work,
            atlas,
            poses: poses(gpu, FEWEST_POSES)?,
            posed: FEWEST_POSES,
            head,
            basis: None,
            waited: [0.0; LEVELS],
        };
        made.head.poses = gpu.address(made.poses)?;
        Ok(made)
    }

    pub fn aim(&mut self, gpu: &mut Gpu, data: &FrameData) -> Result<()> {
        let mut reset = if data.reset != 0 { STALE } else { KEPT };
        if data.instance_count > self.posed {
            gpu.release_buffer(self.poses)?;
            self.posed = data.instance_count.next_power_of_two();
            self.poses = poses(gpu, self.posed)?;
            self.head.poses = gpu.address(self.poses)?;
            reset = STALE;
        }
        let anchor = data.anchor.with_y(-data.home.y).as_dvec3();
        let eye = anchor + data.eye.as_dvec3();
        let kept = self.basis.filter(|basis| {
            let turned = (basis.light - data.light_direction).length() > LIGHT_DRIFT;
            !turned && (eye.dot(basis.light.as_dvec3()) - basis.depth).abs() < DEPTH_DRIFT
        });
        if kept.is_none() {
            reset = if self.basis.is_none() { EMPTY } else { STALE };
        }
        let basis = kept.unwrap_or_else(|| look_along(data.light_direction, eye));
        self.basis = Some(basis);
        let axes = [basis.right, basis.up].map(|axis| axis.as_dvec3());
        let along = |point: DVec3| axes.map(|axis| point.dot(axis));
        let head = &mut *self.head;
        for level in 0..LEVELS {
            (head.first[level], head.offsets[level]) = place_level(level, along(anchor), along(eye));
        }
        let lifted = (anchor.dot(basis.light.as_dvec3()) - basis.depth) / (2.0 * HALF_DEPTH) + 0.5;
        head.axes = [
            basis.right.extend(0.0).to_array(),
            basis.up.extend(0.0).to_array(),
            (basis.light * (0.5 / HALF_DEPTH) as f32)
                .extend(lifted as f32)
                .to_array(),
        ];
        head.pixel = 2.0 * data.tan_y / data.size[1].max(1) as f32;
        head.turn = head.turn.wrapping_add(1).max(1);
        head.reset = reset;
        head.due = 0;
        for level in 0..LEVELS {
            self.waited[level] += data.delta;
            let turn = head.turn % PERIODS[level] == TURNS[level] || data.delta >= SLOW_FRAME;
            if turn && self.waited[level] >= PACES[level] {
                self.waited[level] = 0.0;
                head.due |= 1 << level;
            }
        }
        Ok(())
    }

    pub fn head(&self) -> &[u8] {
        bytes_of(&*self.head)
    }

    pub fn draws() -> [u64; DRAWS] {
        let first = std::mem::offset_of!(SunHead, draws);
        std::array::from_fn(|list| (first + list * size_of::<[u32; 3]>()) as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(level: usize, anchor: DVec3, eye: Vec3, point: Vec3) -> [i32; 2] {
        let basis = look_along(Vec3::new(0.3, 0.8, 0.2).normalize(), DVec3::ZERO);
        let axes = [basis.right, basis.up].map(|axis| axis.as_dvec3());
        let along = |point: DVec3| axes.map(|axis| point.dot(axis));
        let (first, offset) = place_level(level, along(anchor), along(anchor + eye.as_dvec3()));
        let flat = Vec2::new(point.dot(basis.right), point.dot(basis.up));
        let local = flat / (1u32 << level) as f32 + offset;
        assert!(local.min_element() >= 0.0 && local.max_element() < SIDE as f32);
        [first.x + local.x.floor() as i32, first.y + local.y.floor() as i32]
    }

    #[test]
    fn a_page_belongs_to_a_place_and_not_to_the_eye() {
        let point = Vec3::new(7.3, 1.2, -4.4);
        for level in 0..LEVELS {
            let from = cell(level, DVec3::ZERO, Vec3::ZERO, point);
            let to = cell(level, DVec3::ZERO, Vec3::new(9.0, 2.0, -6.0), point);
            assert_eq!(from, to);
        }
    }

    #[test]
    fn a_moved_origin_keeps_the_pages() {
        let (point, way) = (Vec3::new(31.3, 4.2, -17.4), Vec3::new(2048.0, 0.0, -1024.0));
        for level in 0..LEVELS {
            let still = cell(level, DVec3::ZERO, Vec3::ZERO, point);
            assert_eq!(still, cell(level, way.as_dvec3(), -way, point - way));
        }
    }
}
