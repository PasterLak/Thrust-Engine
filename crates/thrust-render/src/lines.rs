use thrust_core::Result;
use thrust_core::bytemuck::{Pod, Zeroable, cast_slice};
use thrust_core::math::{Affine3A, Vec3, vec3};
use thrust_gpu::{BufferId, BufferKind, Gpu};

pub const MAX_LINES: usize = 1 << 16;
const FIRST_ROOM: usize = 1 << 10;
const ROUND: usize = 32;

#[derive(Clone, Copy, PartialEq, Debug, Pod, Zeroable)]
#[repr(C)]
struct LineRecord {
    from: Vec3,
    color: u32,
    to: Vec3,
    width: f32,
}

pub struct Lines {
    records: Vec<LineRecord>,
    width: f32,
    room: usize,
    buffers: Option<[BufferId; 2]>,
}

impl Default for Lines {
    fn default() -> Self {
        Self {
            records: Vec::new(),
            width: 1.5,
            room: 0,
            buffers: None,
        }
    }
}

impl Lines {
    pub fn width(&mut self, pixels: f32) -> &mut Self {
        self.width = pixels.max(1.0);
        self
    }

    pub fn line(&mut self, from: Vec3, to: Vec3, color: [u8; 4]) -> &mut Self {
        if self.records.len() < MAX_LINES && from.is_finite() && to.is_finite() {
            self.records.push(LineRecord {
                from,
                color: u32::from_le_bytes(color),
                to,
                width: self.width,
            });
        }
        self
    }

    pub fn path(&mut self, points: impl IntoIterator<Item = Vec3>, color: [u8; 4]) -> &mut Self {
        let mut points = points.into_iter();
        if let Some(mut last) = points.next() {
            for point in points {
                self.line(last, point, color);
                last = point;
            }
        }
        self
    }

    pub fn arrow(&mut self, from: Vec3, to: Vec3, color: [u8; 4]) -> &mut Self {
        let along = to - from;
        let side = along.any_orthogonal_vector().normalize_or_zero() * along.length() * 0.1;
        let up = along.normalize_or_zero().cross(side);
        let neck = to - along * 0.2;
        self.line(from, to, color);
        for shift in [side, up, -side, -up] {
            self.line(to, neck + shift, color);
        }
        self
    }

    pub fn axes(&mut self, transform: &Affine3A, size: f32) -> &mut Self {
        let middle = Vec3::from(transform.translation);
        let ends = [
            (transform.matrix3.x_axis, [230, 60, 60, 255]),
            (transform.matrix3.y_axis, [90, 210, 70, 255]),
            (transform.matrix3.z_axis, [70, 130, 250, 255]),
        ];
        for (axis, color) in ends {
            self.arrow(middle, middle + Vec3::from(axis) * size, color);
        }
        self
    }

    pub fn cuboid(&mut self, transform: &Affine3A, half: Vec3, color: [u8; 4]) -> &mut Self {
        let corner = |index: usize| {
            let sign = |bit: usize| if index >> bit & 1 == 0 { -1.0 } else { 1.0 };
            transform.transform_point3(half * vec3(sign(0), sign(1), sign(2)))
        };
        for index in 0..8 {
            for bit in 0..3 {
                if index >> bit & 1 == 0 {
                    self.line(corner(index), corner(index | 1 << bit), color);
                }
            }
        }
        self
    }

    pub fn circle(&mut self, center: Vec3, right: Vec3, up: Vec3, color: [u8; 4]) -> &mut Self {
        let point = |step: usize| {
            let (sin, cos) = (step as f32 / ROUND as f32 * std::f32::consts::TAU).sin_cos();
            center + right * cos + up * sin
        };
        self.path((0..=ROUND).map(point), color)
    }

    pub fn sphere(&mut self, center: Vec3, radius: f32, color: [u8; 4]) -> &mut Self {
        let [x, y, z] = [Vec3::X, Vec3::Y, Vec3::Z].map(|axis| axis * radius);
        self.circle(center, x, y, color)
            .circle(center, y, z, color)
            .circle(center, z, x, color)
    }

    pub fn count(&self) -> usize {
        self.records.len()
    }

    pub(crate) fn clear(&mut self) {
        self.records.clear();
        self.width = 1.5;
    }

    pub(crate) fn upload(&mut self, gpu: &mut Gpu) -> Result<()> {
        let count = self.records.len();
        if count == 0 {
            return Ok(());
        }
        if count > self.room {
            for buffer in self.buffers.take().into_iter().flatten() {
                gpu.release_buffer(buffer)?;
            }
            self.room = count.next_power_of_two().max(FIRST_ROOM);
            let bytes = (self.room * size_of::<LineRecord>()) as u64;
            self.buffers = Some([
                gpu.create_buffer(bytes, BufferKind::Upload)?,
                gpu.create_buffer(bytes, BufferKind::Upload)?,
            ]);
        }
        match self.buffers {
            Some(buffers) => gpu.write(buffers[gpu.frame_slot()], 0, cast_slice(&self.records)),
            None => Ok(()),
        }
    }

    pub(crate) fn address(&self, gpu: &Gpu) -> Result<Option<u64>> {
        match self.buffers {
            Some(buffers) if self.count() > 0 => gpu.address(buffers[gpu.frame_slot()]).map(Some),
            _ => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [u8; 4] = [255, 0, 0, 255];

    #[test]
    fn a_box_has_twelve_edges_of_the_right_size() {
        let mut lines = Lines::default();
        lines.cuboid(&Affine3A::IDENTITY, vec3(1.0, 2.0, 3.0), RED);
        assert_eq!(lines.count(), 12);
        let sum: f32 = lines.records.iter().map(|line| line.from.distance(line.to)).sum();
        assert!((sum - 48.0).abs() < 1e-4, "{sum}");
    }

    #[test]
    fn a_sphere_stays_on_its_surface() {
        let mut lines = Lines::default();
        lines.sphere(Vec3::X, 2.0, RED);
        assert_eq!(lines.count(), 3 * ROUND);
        let apart = |point: Vec3| (point.distance(Vec3::X) - 2.0).abs();
        assert!(
            lines
                .records
                .iter()
                .all(|line| apart(line.from) < 1e-5 && apart(line.to) < 1e-5)
        );
    }

    #[test]
    fn what_does_not_fit_or_is_not_a_place_is_left_out() {
        let mut lines = Lines::default();
        lines.line(Vec3::NAN, Vec3::X, RED);
        assert_eq!(lines.count(), 0);
        for _ in 0..MAX_LINES + 5 {
            lines.line(Vec3::ZERO, Vec3::X, RED);
        }
        assert_eq!(lines.count(), MAX_LINES);
        lines.clear();
        assert_eq!(lines.count(), 0);
    }
}
