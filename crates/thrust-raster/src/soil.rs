use crate::backend::{Backend, BufferKind, BufferUse};
use crate::cascades::{Cascade, Eye, boxed};
use thrust_core::math::{DVec3, Mat4, Vec3};
use thrust_core::world::{Origin, Place};
use thrust_core::{Error, Result};
use thrust_scene::{Forest, Globe, Ground, GroundVertex, PATCH_INDICES, PATCH_VERTICES, patch_indices};

const NEAR_END: f64 = 6000.0;
const FAR_START: f64 = 3000.0;
const SMALLEST: f64 = 1e-3;
pub const FAR_SHADE_SIDE: u32 = 2048;
const LEAST_SHADE: f64 = 16_000.0;
const SHADE_REST: u32 = 24;
const SUN_MOVED: f32 = 1e-3;

struct Shade {
    cascade: Cascade,
    center: Place,
    light: Vec3,
    age: u32,
}

struct Patch {
    slot: usize,
    place: Vec3,
    radius: f32,
    fades: f32,
    from: f64,
    to: f64,
}

pub(crate) struct Soil<B: Backend> {
    forest: Forest,
    radius: f64,
    vertices: B::Buffer,
    indices: B::Buffer,
    patches: Vec<Patch>,
    turn: [f32; 4],
    span: [f32; 2],
    shade: Option<Shade>,
    drawn: bool,
}

fn local(globe: &Globe, eye: Place) -> DVec3 {
    let turn = globe.turn.as_dquat().normalize();
    turn.inverse() * (eye - globe.place)
}

impl<B: Backend> Soil<B> {
    pub fn new(device: &B, ground: &Ground, globe: &Globe) -> Result<Self> {
        if !device.has_ground() {
            return Err(Error::new("raster.ground", "this renderer draws no ground"));
        }
        let bytes = ground.patches * PATCH_VERTICES * size_of::<GroundVertex>();
        let indices = patch_indices();
        let list = device.buffer(BufferKind::Indices, indices.len() * 2, BufferUse::Fixed)?;
        device.write_buffer(&list, 0, bytemuck::cast_slice(&indices))?;
        Ok(Self {
            forest: Forest::new(ground.clone(), globe.radius)?,
            radius: globe.radius,
            vertices: device.buffer(BufferKind::Vertices, bytes, BufferUse::Patched)?,
            indices: list,
            patches: Vec::with_capacity(ground.patches),
            turn: globe.turn.to_array(),
            span: [1.0, 2.0],
            shade: None,
            drawn: true,
        })
    }

    pub fn globe(&self) -> usize {
        self.forest.ground().globe
    }

    pub fn is_behind(&self) -> bool {
        self.forest.is_behind()
    }

    pub fn bytes(&self) -> usize {
        B::buffer_bytes(&self.vertices) + B::buffer_bytes(&self.indices)
    }

    pub fn follow(&mut self, device: &B, globe: &Globe, eye: Place, head: Vec3, whole: bool) -> Result<()> {
        self.patches.clear();
        let eye = local(globe, eye);
        if self.radius / eye.length().max(1.0) < SMALLEST {
            return Ok(());
        }
        let vertices = &self.vertices;
        let write = |slot: usize, values: &[GroundVertex]| {
            let start = slot * PATCH_VERTICES * size_of::<GroundVertex>();
            device.write_buffer(vertices, start, bytemuck::cast_slice(values))
        };
        if whole {
            self.forest.finish(eye, write)?;
        } else {
            self.forest.follow(eye, write)?;
        }
        self.turn = globe.turn.normalize().to_array();
        let turn = globe.turn.as_dquat().normalize();
        let (mut nearest, mut farthest) = (f64::MAX, FAR_START * 2.0);
        for shown in self.forest.shown() {
            let away = shown.way.length();
            let patch = Patch {
                slot: shown.slot,
                place: (turn * shown.way + head.as_dvec3()).as_vec3(),
                radius: shown.radius as f32,
                fades: shown.fades as f32,
                from: away - shown.radius,
                to: away + shown.radius,
            };
            (nearest, farthest) = (nearest.min(patch.from), farthest.max(patch.to));
            self.patches.push(patch);
        }
        self.patches.sort_unstable_by(|a, b| a.from.total_cmp(&b.from));
        self.span = [(nearest * 0.7).max(FAR_START) as f32, farthest as f32 * 1.01];
        Ok(())
    }

    pub fn shift(&mut self, way: Vec3) {
        if let Some(shade) = &mut self.shade {
            shade.cascade.matrix *= Mat4::from_translation(way);
            shade.cascade.volume.shift(way);
        }
    }

    pub fn shade(&self) -> Option<Cascade> {
        self.shade.as_ref().map(|shade| shade.cascade)
    }

    pub fn follow_sun(&mut self, light: Option<Vec3>, origin: Origin, head: Vec3, globe: &Globe) {
        let Some(light) = light else {
            self.shade = None;
            return;
        };
        let center = origin.place(head);
        let height = globe.seen(center).height;
        let radius = (height * 5.0).max(LEAST_SHADE).min(self.radius);
        if let Some(shade) = &mut self.shade {
            shade.age += 1;
            let moved = (shade.center - center).length();
            let same = f64::from(shade.cascade.end);
            let stale = shade.age > SHADE_REST && self.forest.is_behind();
            let kept = moved < same * 0.04 && (0.8..1.25).contains(&(radius / same));
            if kept && !stale && shade.light.distance(light) < SUN_MOVED {
                return;
            }
        }
        let radius = radius as f32;
        self.drawn = false;
        self.shade = Some(Shade {
            cascade: boxed(
                head,
                light,
                FAR_SHADE_SIDE,
                [radius, radius * 0.5],
                origin.anchor(),
            ),
            center,
            light,
            age: 0,
        });
    }

    pub fn cast(&self, device: &mut B, cascade: &Cascade) {
        device.begin_ground_cast(&self.indices, cascade.matrix);
        for patch in &self.patches {
            if cascade.volume.touches(patch.place, patch.radius) {
                self.put(device, patch);
            }
        }
    }

    pub fn is_shade_due(&self) -> bool {
        !self.drawn
    }

    pub fn shade_drawn(&mut self) {
        self.drawn = true;
    }

    fn put(&self, device: &mut B, patch: &Patch) {
        let place = patch.place.extend(patch.fades).to_array();
        let start = patch.slot * PATCH_VERTICES * size_of::<GroundVertex>();
        device.draw_patch(
            &self.vertices,
            start,
            [self.turn, place, [patch.radius, 0.0, 0.0, 0.0]],
            PATCH_INDICES as u32,
        );
    }

    pub fn draw(&self, device: &mut B, eye: &Eye, matrix: Mat4, far: bool) {
        let lens = if far {
            eye.matrix(self.span[0], self.span[1])
        } else {
            matrix
        };
        let volume = eye.volume();
        device.begin_ground(&self.indices, lens);
        for patch in &self.patches {
            let wanted = if far {
                patch.to > FAR_START
            } else {
                patch.from < NEAR_END
            };
            if wanted && volume.touches(patch.place, patch.radius) {
                self.put(device, patch);
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.patches.is_empty()
    }

    pub fn delete(self, device: &B) {
        device.delete_buffer(self.vertices);
        device.delete_buffer(self.indices);
    }
}

pub fn reversed(lens: Mat4) -> Mat4 {
    let mut rows = lens.transpose();
    rows.z_axis = (rows.w_axis - rows.z_axis) * 0.5;
    rows.transpose()
}

#[cfg(test)]
mod tests {
    use super::*;
    use thrust_core::math::{Vec3, vec4};

    fn lens(near: f32, far: f32) -> Mat4 {
        let span = near - far;
        Mat4::from_cols(
            vec4(1.0, 0.0, 0.0, 0.0),
            vec4(0.0, 1.0, 0.0, 0.0),
            vec4(0.0, 0.0, (far + near) / span, -1.0),
            vec4(0.0, 0.0, 2.0 * far * near / span, 0.0),
        )
    }

    #[test]
    fn far_ground_is_nearer_with_more_depth() {
        let lens = lens(3000.0, 400_000.0);
        let depth = |away: f32| {
            let place = reversed(lens) * vec4(0.0, 0.0, -away, 1.0);
            place.z / place.w
        };
        assert!((depth(3000.0) - 1.0).abs() < 1e-4);
        assert!(depth(400_000.0).abs() < 1e-4);
        assert!(depth(5000.0) > depth(50_000.0));
        let spot = Vec3::new(1.0, 2.0, -9000.0).extend(1.0);
        assert_eq!((reversed(lens) * spot).w, (lens * spot).w);
    }
}
