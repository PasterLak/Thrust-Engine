use crate::boards::Boards;
use crate::decals::Decals;
use crate::frame::FrameData;
use crate::guides::Guides;
use crate::lamps::Lamps;
use crate::loading::{InstanceRecord, Scene};
use crate::particles::Particles;
use crate::ripples::Ripples;
use crate::shadows::Shadows;
use crate::tracks::Tracks;
use crate::tree::Bounds;
use crate::volumes::Volumes;
use thrust_core::Result;
use thrust_core::bytemuck::{Pod, Zeroable};
use thrust_core::math::{Mat4, Vec2, Vec3, Vec3A};
use thrust_gpu::Gpu;

const GROUP: u32 = 64;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct ShiftPush {
    instances: u64,
    particles: u64,
    way: Vec3,
    instance_count: u32,
    particle_count: u32,
    trail_count: u32,
    trails: u64,
}

impl ShiftPush {
    pub fn new(gpu: &Gpu, scene: &Scene, way: Vec3) -> Result<Self> {
        Ok(Self {
            instances: gpu.address(scene.instances)?,
            particles: gpu.address(scene.particles.pool)?,
            way,
            instance_count: scene.instance_count.max(scene.active_instances()),
            particle_count: scene.particles.ring.capacity,
            trail_count: scene.particles.extras.trails.capacity,
            trails: scene.particles.extras.trail_address(),
        })
    }

    pub fn groups(&self) -> [u32; 2] {
        let most = self.instance_count.max(self.particle_count).max(self.trail_count);
        [most.div_ceil(GROUP), 1]
    }
}

fn aside(way: Vec3) -> Vec2 {
    Vec2::new(way.x, way.z)
}

fn move_rows(rows: &mut [f32; 12], way: Vec3) {
    for (axis, way) in way.to_array().into_iter().enumerate() {
        rows[axis * 4 + 3] -= way;
    }
}

fn move_inverse(rows: &mut [[f32; 4]], way: Vec3) {
    for row in rows {
        row[3] += Vec3::new(row[0], row[1], row[2]).dot(way);
    }
}

fn move_bounds(bounds: &mut [Option<Bounds>], way: Vec3) {
    for bounds in bounds.iter_mut().flatten() {
        bounds.low -= way;
        bounds.high -= way;
    }
}

fn move_records(records: &mut [InstanceRecord], way: Vec3) {
    for record in records {
        move_rows(&mut record.transform, way);
    }
}

pub(crate) fn move_frame(frame: &mut FrameData, way: Vec3) {
    frame.view_projection *= Mat4::from_translation(way);
    frame.eye -= way;
}

impl Scene {
    pub fn shift(&mut self, way: Vec3) {
        move_records(&mut self.placement.records, way);
        if let Some(live) = &mut self.live {
            move_records(&mut live.instances.records, way);
        }
        if let Some(tracks) = &mut self.tracks {
            tracks.shift(way);
        }
        self.guides.shift(way);
        self.lamps.shift(way);
        self.decals.shift(way);
        self.particles.shift(way);
    }
}

impl Guides {
    fn shift(&mut self, way: Vec3) {
        for record in &mut self.list.records {
            move_rows(&mut record.now, way);
            move_rows(&mut record.before, way);
        }
        self.stale = crate::guides::COPIES + 1;
    }
}

impl Lamps {
    fn shift(&mut self, way: Vec3) {
        for record in &mut self.records {
            record.position = (Vec3::from(record.position) - way).to_array();
        }
        move_bounds(&mut self.bounds, way);
        self.moved = true;
    }
}

impl Decals {
    fn shift(&mut self, way: Vec3) {
        for record in &mut self.records {
            move_inverse(&mut record.rows, way);
        }
        move_bounds(&mut self.places, way);
        move_bounds(&mut self.bounds, way);
        self.changed = true;
    }
}

impl Particles {
    fn shift(&mut self, way: Vec3) {
        self.extras.glows.shift(way);
        for burst in &mut self.queued {
            burst.position -= way;
        }
    }
}

impl Volumes {
    pub fn shift(&mut self, way: Vec3) {
        for emitter in &mut self.emitters {
            emitter.position = (Vec3::from(emitter.position) - way).to_array();
        }
        self.smokes.shift(way);
    }
}

impl Boards {
    pub fn shift(&mut self, way: Vec3) {
        for board in self.slots.iter_mut().filter_map(|slot| slot.board.as_mut()) {
            board.transform.translation -= Vec3A::from(way);
        }
    }
}

impl Ripples {
    pub fn shift(&mut self, way: Vec3) {
        for stirrer in self.stirrers.iter_mut().chain(&mut self.earlier) {
            stirrer.place -= way;
        }
        if self.awake() {
            self.center -= aside(way);
            self.before -= aside(way);
        }
    }
}

impl Shadows {
    pub fn shift(&mut self, way: Vec3) {
        for view in &mut self.head.views {
            move_inverse(&mut view.rows, way);
        }
        for center in &mut self.centers {
            *center -= way;
        }
    }
}

impl Tracks {
    fn shift(&mut self, way: Vec3) {
        let flat = aside(way);
        let data = &mut self.data;
        for print in &mut data.prints {
            (print.place, print.height) = (print.place - flat, print.height - way.y);
        }
        for splash in &mut data.splashes {
            (splash.place, splash.height) = (splash.place - flat, splash.height - way.y);
        }
        let pressers = data.pressers.iter_mut().chain(&mut data.earlier);
        for presser in pressers.chain(&mut self.settled) {
            if presser.radius > 0.0 {
                (presser.place, presser.height) = (presser.place - flat, presser.height - way.y);
            }
        }
        data.center -= flat;
        data.walker -= flat;
        self.searched -= flat;
        self.before -= flat;
        for slot in &mut self.slots {
            slot.walker -= flat;
        }
        for lawn in &mut self.lawns {
            lawn.center -= flat;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use thrust_core::math::vec3;

    #[test]
    fn a_moved_origin_keeps_every_place_where_it_was() {
        let way = vec3(1024.0, 0.0, -2048.0);
        let spot = vec3(1030.0, 2.0, -2040.0);
        let mut rows = [[0.5, 0.0, 0.0, 3.0], [0.0, 0.0, 2.0, 1.0]];
        let seen = |rows: &[[f32; 4]; 2], spot: Vec3| {
            rows.map(|row| Vec3::new(row[0], row[1], row[2]).dot(spot) + row[3])
        };
        let before = seen(&rows, spot);
        move_inverse(&mut rows, way);
        assert_eq!(seen(&rows, spot - way), before);
        let mut placed = [0.0; 12];
        (placed[3], placed[7], placed[11]) = (spot.x, spot.y, spot.z);
        move_rows(&mut placed, way);
        assert_eq!([placed[3], placed[7], placed[11]], (spot - way).to_array());
        let mut frame = FrameData::zeroed();
        (frame.view_projection, frame.eye) = (Mat4::from_translation(vec3(1.0, 2.0, 3.0)), spot);
        let clip = frame.view_projection.transform_point3(spot);
        move_frame(&mut frame, way);
        assert_eq!(frame.view_projection.transform_point3(spot - way), clip);
        assert_eq!(frame.eye, spot - way);
    }
}
