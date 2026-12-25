use super::Renderer;
use super::shaders::Shader;
use crate::globes::Globes;
use crate::shifting::{ShiftPush, move_frame};
use thrust_core::Result;
use thrust_core::bytemuck::bytes_of;
use thrust_core::math::Vec3;
use thrust_core::world::{Origin, Shift};
use thrust_gpu::{Commands, Dispatch, Gpu, Groups};
use thrust_scene::Space;

impl Renderer {
    pub fn origin(&self) -> Origin {
        self.origin
    }

    pub fn set_origin(&mut self, origin: Origin) {
        self.origin = origin;
    }

    pub fn shift(&mut self, shift: Shift) {
        if shift.is_none() {
            return;
        }
        let way = shift.meters();
        let Some(scene) = &mut self.scene else {
            self.origin = self.origin.moved(shift);
            return;
        };
        scene.shift(way);
        self.origin = self.origin.moved(shift);
        self.home -= way;
        self.waiting_shift = Some(self.waiting_shift.unwrap_or(Vec3::ZERO) + way);
        self.volumes.shift(way);
        self.boards.shift(way);
        if let Some(ripples) = &mut self.ripples {
            ripples.shift(way);
        }
        if let Some(rooms) = &mut self.rooms {
            rooms.shadows.shift(way);
        }
        if let Some(shadows) = &mut self.shadows {
            shadows.shift(way);
        }
        for origin in [
            self.ruts.as_mut().map(|ruts| &mut ruts.record.origin),
            self.shroud.as_mut().map(|shroud| &mut shroud.origin),
        ]
        .into_iter()
        .flatten()
        {
            *origin = [origin[0] - way.x, origin[1] - way.z];
        }
        if let Some(previous) = &mut self.previous {
            move_frame(previous, way);
        }
        for eye in self.second.iter_mut().chain(&mut self.panes) {
            eye.shift(way);
        }
    }

    pub fn set_space(&mut self, gpu: &mut Gpu, space: Option<&Space>) -> Result<()> {
        let Some(space) = space else {
            return self.globes.take().map_or(Ok(()), |globes| globes.release(gpu));
        };
        let globes = match &mut self.globes {
            Some(globes) => globes,
            None => self.globes.insert(Globes::new(gpu)?),
        };
        globes.set(space)
    }

    pub(super) fn take_shift(&mut self, gpu: &Gpu) -> Result<Option<ShiftPush>> {
        let way = self.waiting_shift.take();
        way.zip(self.scene.as_ref())
            .map(|(way, scene)| ShiftPush::new(gpu, scene, way))
            .transpose()
    }

    pub(super) fn record_shift(&self, commands: &mut Commands<'_>, push: Option<ShiftPush>) -> Result<()> {
        let Some(push) = push else {
            return Ok(());
        };
        commands.dispatch(&Dispatch {
            name: "shift",
            pipeline: self.pipelines.compute(Shader::Shift)?,
            push: bytes_of(&push),
            groups: Groups::Count(push.groups()),
        })?;
        commands.settle();
        Ok(())
    }
}
