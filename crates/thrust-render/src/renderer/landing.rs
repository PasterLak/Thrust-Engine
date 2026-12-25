use super::Renderer;
use crate::globes::Globes;
use crate::guides::COPIES;
use crate::soil::Soil;
use thrust_core::math::Vec3;
use thrust_core::{Error, Result};
use thrust_gpu::Gpu;
use thrust_scene::{Globe, Ground, Space};

impl Renderer {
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

    pub fn set_ground(&mut self, ground: Option<&Ground>) -> Result<()> {
        let soil = self.scene.as_mut().and_then(|scene| scene.soil.as_mut());
        let (soil, ground) = match (soil, ground) {
            (None, None) => return Ok(()),
            (Some(soil), None) => return soil.set(None, &Globe::default()),
            (Some(soil), Some(ground)) => (soil, ground),
            (None, Some(_)) => {
                let text = "SceneDesc::ground_patches is 0";
                return Err(Error::new("render.room", text));
            }
        };
        let space = self.globes.as_ref().and_then(Globes::space);
        let globe = space.and_then(|space| space.globes.get(ground.globe));
        let missing = || Error::new("render.ground", "a ground needs the globe it lies on");
        soil.set(Some(ground), globe.ok_or_else(missing)?)
    }

    pub fn finish_ground(&mut self, gpu: &mut Gpu, eye: Vec3) -> Result<()> {
        self.follow_ground(gpu, eye, true)
    }

    pub fn is_ground_behind(&self) -> bool {
        let soil = self.scene.as_ref().and_then(|scene| scene.soil.as_ref());
        soil.is_some_and(Soil::is_behind)
    }

    pub(super) fn follow_ground(&mut self, gpu: &mut Gpu, eye: Vec3, whole: bool) -> Result<()> {
        let space = self.globes.as_ref().and_then(Globes::space);
        let Some(scene) = &mut self.scene else {
            return Ok(());
        };
        let (Some(soil), Some(space)) = (&mut scene.soil, space) else {
            return Ok(());
        };
        let Some(globe) = soil.globe().and_then(|globe| space.globes.get(globe)) else {
            if soil.hide(&mut scene.guides.list.records) {
                scene.guides.stale = COPIES + 1;
            }
            return Ok(());
        };
        let place = self.origin.place(eye);
        scene.guides.stale = COPIES + 1;
        soil.follow(gpu, (globe, place), eye, &mut scene.guides.list.records, whole)
    }

    pub(super) fn upload_ground(&mut self, gpu: &mut Gpu) -> Result<()> {
        if let Some(dresses) = self.scene.as_mut().and_then(|scene| scene.dresses.as_mut()) {
            dresses.write(gpu)?;
        }
        let soil = self.scene.as_mut().and_then(|scene| scene.soil.as_mut());
        if let (Some(soil), Some(globes)) = (soil, &self.globes) {
            soil.upload(gpu, |globe| globes.slot(globe))?;
        }
        Ok(())
    }
}
