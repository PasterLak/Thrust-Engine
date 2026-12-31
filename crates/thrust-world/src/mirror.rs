use crate::{Camera, Follower, Light, Model, Pose};
use thrust_core::Result;
use thrust_core::math::Vec3;
use thrust_core::world::Shift;
use thrust_ecs::{Entity, QueryState, With, World};
use thrust_scene::{SceneHost, View};

struct Eye {
    entity: Entity,
    before: Pose,
    now: Pose,
    vertical_fov: f32,
    fresh: bool,
}

pub struct Mirror {
    pub models: Follower<Model>,
    pub lights: Follower<Light>,
    cameras: QueryState<(Entity, &'static Camera), With<Pose>>,
    eye: Option<Eye>,
}

impl Mirror {
    pub fn new(world: &mut World) -> Result<Self> {
        Ok(Self {
            models: Follower::new(world)?,
            lights: Follower::new(world)?,
            cameras: world.query()?,
            eye: None,
        })
    }

    pub fn follow(&mut self, world: &mut World) -> Result<()> {
        self.models.follow(world)?;
        self.lights.follow(world)?;
        let mut first: Option<(Entity, f32)> = None;
        self.cameras.on(world)?.each(|(entity, camera)| {
            if first.is_none_or(|(other, _)| entity < other) {
                first = Some((entity, camera.vertical_fov));
            }
        });
        self.eye = first.and_then(|(entity, vertical_fov)| {
            let now = Pose::in_world(world, entity)?;
            let old = self.eye.as_ref().filter(|eye| eye.entity == entity);
            Some(Eye {
                entity,
                before: old.map_or(now, |eye| eye.now),
                now,
                vertical_fov,
                fresh: old.is_none_or(|eye| eye.fresh),
            })
        });
        Ok(())
    }

    pub fn show(&mut self, host: &mut dyn SceneHost, part: f32) -> Result<()> {
        self.models.show(host, part)?;
        self.lights.show(host, part)
    }

    pub fn view(&mut self, part: f32, time: f32, delta: f32) -> Option<View> {
        let eye = self.eye.as_mut()?;
        let pose = eye.before.between(&eye.now, part);
        Some(View {
            eye: pose.position,
            forward: pose.rotation * Vec3::NEG_Z,
            vertical_fov: eye.vertical_fov,
            time,
            delta,
            reset: std::mem::take(&mut eye.fresh),
            debug: 0,
        })
    }

    pub fn leap(&mut self, entity: Entity) {
        self.models.leap(entity);
        self.lights.leap(entity);
        if let Some(eye) = self.eye.as_mut().filter(|eye| eye.entity == entity) {
            (eye.before, eye.fresh) = (eye.now, true);
        }
    }

    pub fn shift(&mut self, shift: Shift) {
        let way = shift.meters();
        self.models.shift(way);
        self.lights.shift(way);
        if let Some(eye) = &mut self.eye {
            eye.before.position -= way;
            eye.now.position -= way;
        }
    }

    pub fn forget(&mut self) {
        self.models.forget();
        self.lights.forget();
        if let Some(eye) = &mut self.eye {
            eye.fresh = true;
        }
    }
}
