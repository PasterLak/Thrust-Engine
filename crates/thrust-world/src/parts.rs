use crate::{Pose, Shown};
use thrust_core::Result;
use thrust_core::math::{Affine3A, Vec3};
use thrust_ecs::Component;
use thrust_reflect::reflect;
use thrust_scene::{Instance, InstanceId, Lamp, LampId, MeshId, Motion, SceneHost, Visibility};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Model {
    pub mesh: MeshId,
    pub size: Vec3,
    pub visibility: Visibility,
    pub motion: Motion,
    pub shown: bool,
}
impl Component for Model {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light(pub Lamp);
impl Component for Light {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub vertical_fov: f32,
}
reflect!(struct Camera { vertical_fov });
impl Component for Camera {}

impl Default for Camera {
    fn default() -> Self {
        Self { vertical_fov: 0.9 }
    }
}

impl Model {
    pub fn new(mesh: MeshId) -> Self {
        Self {
            mesh,
            size: Vec3::ONE,
            visibility: Visibility::Solid,
            motion: Motion::Still,
            shown: true,
        }
    }

    fn transform(&self, pose: &Pose) -> Affine3A {
        pose.transform() * Affine3A::from_scale(self.size)
    }
}

impl Shown for Model {
    type Id = InstanceId;

    fn add(&self, host: &mut dyn SceneHost, pose: &Pose) -> Result<InstanceId> {
        let instance = host.add_instance(&Instance {
            mesh: self.mesh,
            transform: self.transform(pose),
            visibility: self.visibility,
            motion: self.motion,
        })?;
        if !self.shown {
            host.guide(instance, None);
        }
        Ok(instance)
    }

    fn place(&self, host: &mut dyn SceneHost, id: InstanceId, pose: &Pose) -> Result<()> {
        host.guide(id, self.shown.then(|| self.transform(pose)));
        Ok(())
    }

    fn remove(host: &mut dyn SceneHost, id: InstanceId) -> Result<()> {
        host.remove_instance(id)
    }

    fn needs_another(&self, old: &Self) -> bool {
        (self.mesh, self.visibility, self.motion) != (old.mesh, old.visibility, old.motion)
    }
}

impl Light {
    fn lamp(&self, pose: &Pose) -> Lamp {
        let mut lamp = self.0;
        lamp.position = pose.position + pose.rotation * (lamp.position * pose.scale);
        if let Some(spot) = &mut lamp.spot {
            (spot.direction, spot.up) = (pose.rotation * spot.direction, pose.rotation * spot.up);
        }
        if let Some(panel) = &mut lamp.panel {
            (panel.direction, panel.up) = (pose.rotation * panel.direction, pose.rotation * panel.up);
        }
        lamp
    }
}

impl Shown for Light {
    type Id = LampId;

    fn add(&self, host: &mut dyn SceneHost, pose: &Pose) -> Result<LampId> {
        host.add_lamp(&self.lamp(pose))
    }

    fn place(&self, host: &mut dyn SceneHost, id: LampId, pose: &Pose) -> Result<()> {
        host.set_lamp(id, &self.lamp(pose))
    }

    fn remove(host: &mut dyn SceneHost, id: LampId) -> Result<()> {
        host.remove_lamp(id)
    }
}
