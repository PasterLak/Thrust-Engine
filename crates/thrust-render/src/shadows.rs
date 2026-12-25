use crate::frame::FrameData;
use thrust_core::Result;
use thrust_core::bytemuck::{Pod, Zeroable, bytes_of};
use thrust_core::math::Vec3;
use thrust_gpu::{BufferId, BufferKind, Format, Gpu, ImageDesc, ImageId};

pub(crate) const VIEWS: usize = 4;
pub(crate) const ROOFS: usize = VIEWS - 1;
const CASCADES: usize = ROOFS;
const LISTS: usize = 2;
const LIMIT: u32 = 1 << 17;
const CANDIDATES: u32 = 1 << 18;
const ITEM_BYTES: u64 = 8;
const ROW: u32 = 256;
const SUN_SIZE: u32 = 2048;
const ROOF_SIZE: u32 = 1024;
const ROOF_REACH: f32 = 128.0;
const ROOF_LOW: f32 = -100.0;
const ROOF_HEIGHT: f32 = 400.0;
const ROOF_PERIOD: u32 = 64;
const LOGARITHMIC: f32 = 0.7;
const NEAREST_SHARE: f32 = 0.01;
const RADIUS_STEPS: f32 = 4.0;
const CASTER_ROOM: f32 = 150.0;
const PERIODS: [u32; CASCADES] = [1, 2, 4];
const TURNS: [u32; CASCADES] = [0, 0, 1];
const PACES: [f32; CASCADES] = [1.0 / 120.0, 1.0 / 60.0, 1.0 / 30.0];
const SLOW_FRAME: f32 = 0.02;
const DRIFT: f32 = 0.04;
const MARGIN: f32 = 1.0 + DRIFT;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct ShadowView {
    pub(crate) rows: [[f32; 4]; 3],
    texel: f32,
    scale: f32,
    map: u32,
    due: u32,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct ShadowHead {
    groups: [u32; 4],
    draws: [[u32; 3]; VIEWS * LISTS],
    drawn: [u32; VIEWS * LISTS],
    pub(crate) views: [ShadowView; VIEWS],
    items: u64,
    candidates: u64,
    limit: u32,
    candidate_count: u32,
    candidate_limit: u32,
    padding: u32,
}

pub(crate) struct Shadows {
    pub work: BufferId,
    pub maps: [ImageId; VIEWS],
    pub(crate) head: ShadowHead,
    pub(crate) centers: [Vec3; CASCADES],
    waited: [f32; CASCADES],
    fresh: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Ball {
    center: Vec3,
    radius: f32,
}

fn splits([near, far]: [f32; 2]) -> [f32; CASCADES + 1] {
    let first = near.max(far * NEAREST_SHARE);
    let mut edges = std::array::from_fn(|index| {
        let share = index as f32 / CASCADES as f32;
        let even = first + (far - first) * share;
        let steep = first * (far / first).powf(share);
        even + (steep - even) * LOGARITHMIC
    });
    edges[0] = near;
    edges
}

fn surround(data: &FrameData, near: f32, far: f32) -> Ball {
    let slope = data.tan_x * data.tan_x + data.tan_y * data.tan_y;
    let ahead = ((near + far) * 0.5 * (1.0 + slope)).min(far);
    let corner = |depth: f32| (slope * depth * depth + (depth - ahead) * (depth - ahead)).sqrt();
    let radius = corner(near).max(corner(far)) * MARGIN;
    Ball {
        center: data.eye + data.forward * ahead,
        radius: ((radius.log2() * RADIUS_STEPS).ceil() / RADIUS_STEPS).exp2(),
    }
}

fn look_along(light: Vec3, ball: Ball, map: u32, anchor: Vec3) -> ShadowView {
    let level = if light.y.abs() > 0.99 { Vec3::X } else { Vec3::Y };
    let right = level.cross(light).normalize();
    let up = light.cross(right);
    let scale = 1.0 / ball.radius;
    let texel = ball.radius * 2.0 / SUN_SIZE as f32;
    let aside = |axis: Vec3| {
        let (axis64, step) = (axis.as_dvec3(), f64::from(texel));
        let start = anchor.as_dvec3().dot(axis64);
        let middle = ((start + ball.center.as_dvec3().dot(axis64)) / step).floor() * step - start;
        (axis * scale).extend(-middle as f32 * scale).to_array()
    };
    let depth = 0.5 / (ball.radius + CASTER_ROOM);
    let along = (light * depth).extend(0.5 - ball.center.dot(light) * depth);
    ShadowView {
        rows: [aside(right), aside(up), along.to_array()],
        texel,
        scale,
        map,
        due: 1,
    }
}

fn look_down(map: u32) -> ShadowView {
    let scale = 1.0 / ROOF_REACH;
    ShadowView {
        rows: [
            [scale, 0.0, 0.0, 0.0],
            [0.0, 0.0, scale, 0.0],
            [0.0, 1.0 / ROOF_HEIGHT, 0.0, -ROOF_LOW / ROOF_HEIGHT],
        ],
        texel: ROOF_REACH * 2.0 / ROOF_SIZE as f32,
        scale,
        map,
        due: 1,
    }
}

impl Shadows {
    pub fn new(gpu: &mut Gpu) -> Result<Self> {
        let head_bytes = size_of::<ShadowHead>() as u64;
        let item_bytes = u64::from(LIMIT) * ITEM_BYTES * VIEWS as u64;
        let bytes = head_bytes + item_bytes + u64::from(CANDIDATES) * ITEM_BYTES;
        let work = gpu.create_buffer(bytes, BufferKind::Device)?;
        let mut map = |side| {
            gpu.create_image(ImageDesc {
                width: side,
                height: side,
                mips: 1,
                format: Format::Depth32Float,
            })
        };
        let maps = [map(SUN_SIZE)?, map(SUN_SIZE)?, map(SUN_SIZE)?, map(ROOF_SIZE)?];
        let mut head = ShadowHead {
            groups: [0, 1, 1, 0],
            draws: [[ROW, 0, 1]; VIEWS * LISTS],
            items: gpu.address(work)? + head_bytes,
            candidates: gpu.address(work)? + head_bytes + item_bytes,
            candidate_limit: CANDIDATES,
            limit: LIMIT,
            ..ShadowHead::zeroed()
        };
        head.views[ROOFS] = look_down(maps[ROOFS].slot());
        Ok(Self {
            work,
            maps,
            head,
            centers: [Vec3::ZERO; CASCADES],
            waited: [0.0; CASCADES],
            fresh: true,
        })
    }

    pub fn aim(&mut self, data: &FrameData, range: [f32; 2]) {
        let every = data.reset != 0 || self.fresh;
        self.fresh = false;
        let edges = splits(range);
        let anchor = data.anchor.with_y(-data.home.y);
        for index in 0..CASCADES {
            let ball = surround(data, edges[index], edges[index + 1]);
            let moved = (ball.center - self.centers[index]).length() > ball.radius * DRIFT;
            self.waited[index] += data.delta;
            let turn = data.index % PERIODS[index] == TURNS[index] && self.waited[index] >= PACES[index];
            let waits = !turn && data.delta < SLOW_FRAME;
            if waits && !every && !moved {
                self.head.views[index].due = 0;
                continue;
            }
            self.waited[index] = 0.0;
            self.centers[index] = ball.center;
            self.head.views[index] = look_along(data.light_direction, ball, self.maps[index].slot(), anchor);
        }
        let weather = data.rain + data.wetness + data.snow + data.snowfall > 0.0;
        let turn = weather && data.index.is_multiple_of(ROOF_PERIOD);
        self.head.views[ROOFS].due = u32::from(every || turn);
    }

    pub fn due(&self) -> impl Iterator<Item = usize> {
        (0..VIEWS).filter(|index| self.head.views[*index].due != 0)
    }

    pub fn head(&self) -> &[u8] {
        bytes_of(&self.head)
    }

    pub fn draws(view: usize) -> [u64; LISTS] {
        let first = std::mem::offset_of!(ShadowHead, draws);
        std::array::from_fn(|list| (first + (view * LISTS + list) * size_of::<[u32; 3]>()) as u64)
    }

    pub fn size(view: usize) -> [u32; 2] {
        [if view == ROOFS { ROOF_SIZE } else { SUN_SIZE }; 2]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera() -> FrameData {
        FrameData {
            eye: Vec3::new(10.0, 40.0, -5.0),
            forward: Vec3::new(0.0, -0.6, 0.8),
            tan_x: 0.8,
            tan_y: 0.45,
            ..FrameData::zeroed()
        }
    }

    fn seen(view: &ShadowView, point: Vec3) -> [f32; 3] {
        view.rows.map(|[x, y, z, w]| Vec3::new(x, y, z).dot(point) + w)
    }

    #[test]
    fn slices_follow_each_other_up_to_the_far_end() {
        let edges = splits([20.0, 420.0]);
        assert_eq!([edges[0], edges[CASCADES]], [20.0, 420.0]);
        assert!(edges.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(splits([0.0, 300.0]).iter().all(|edge| edge.is_finite()));
    }

    #[test]
    fn a_moved_origin_keeps_the_grid_of_a_map() {
        let light = Vec3::new(0.3, 0.8, 0.2).normalize();
        let (center, way) = (Vec3::new(31.0, 4.0, -17.0), Vec3::new(2048.0, 0.0, -1024.0));
        let at = |center, anchor| look_along(light, Ball { center, radius: 24.0 }, 0, anchor);
        let still = seen(&at(center, Vec3::ZERO), center);
        let moved = seen(&at(center - way, way), center - way);
        assert!((0..2).all(|axis| (still[axis] - moved[axis]).abs() * SUN_SIZE as f32 * 0.5 < 0.05));
    }

    #[test]
    fn a_map_covers_its_slice_of_the_view() {
        let data = camera();
        let light = Vec3::new(0.3, 0.8, 0.2).normalize();
        let view = look_along(light, surround(&data, 20.0, 90.0), 0, Vec3::ZERO);
        let right = Vec3::X;
        let up = right.cross(data.forward);
        for depth in [20.0, 90.0] {
            for [x, y] in [[-1.0, -1.0], [1.0, -1.0], [-1.0, 1.0], [1.0, 1.0]] {
                let ray = data.forward + right * (x * data.tan_x) + up * (y * data.tan_y);
                let [across, along, height] = seen(&view, data.eye + ray * depth);
                assert!(across.abs() <= 1.0 && along.abs() <= 1.0);
                assert!((0.0..=1.0).contains(&height));
            }
        }
        let [_, _, low] = seen(&view, Vec3::ZERO);
        let [_, _, high] = seen(&view, light);
        assert!(high > low);
    }

    #[test]
    fn a_small_step_keeps_the_texels_in_place() {
        let light = Vec3::new(0.3, 0.8, 0.2).normalize();
        let at = |center| look_along(light, Ball { center, radius: 64.0 }, 0, Vec3::ZERO);
        let (from, to) = (at(Vec3::ZERO), at(Vec3::new(0.7, 0.1, 0.4)));
        for row in 0..2 {
            let texels = (from.rows[row][3] - to.rows[row][3]) * SUN_SIZE as f32 * 0.5;
            assert!((texels - texels.round()).abs() < 1e-2);
        }
    }
}
