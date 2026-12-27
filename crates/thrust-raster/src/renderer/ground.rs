use super::Renderer;
use crate::backend::Backend;
use crate::soil::Soil;
use thrust_core::math::Vec3;
use thrust_core::{Error, Result};
use thrust_scene::{Ground, Sky};

impl<B: Backend> Renderer<B> {
    pub fn set_ground(&mut self, ground: Option<&Ground>) -> Result<()> {
        self.device.make_current()?;
        if let Some(soil) = self.soil.take() {
            soil.delete(&self.device);
        }
        let Some(ground) = ground else {
            return Ok(());
        };
        let space = self.globes.space();
        let globe = space.and_then(|space| space.globes.get(ground.globe));
        let missing = || Error::new("raster.ground", "a ground needs the globe it lies on");
        self.soil = Some(Soil::new(&self.device, ground, globe.ok_or_else(missing)?)?);
        self.device.check("set ground")
    }

    pub fn finish_ground(&mut self, eye: Vec3) -> Result<()> {
        self.device.make_current()?;
        self.follow_ground(eye, true)
    }

    pub fn is_ground_behind(&self) -> bool {
        self.soil.as_ref().is_some_and(Soil::is_behind)
    }

    pub(super) fn follow_ground(&mut self, eye: Vec3, whole: bool) -> Result<()> {
        let (Some(soil), Some(space)) = (&mut self.soil, self.globes.space()) else {
            return Ok(());
        };
        let Some(globe) = space.globes.get(soil.globe()) else {
            return Ok(());
        };
        soil.follow(&self.device, globe, self.origin.place(eye), eye, whole)
    }

    pub(super) fn follow_sun(&mut self, eye: Vec3, sky: &Sky) {
        let (Some(soil), Some(space)) = (&mut self.soil, self.globes.space()) else {
            return;
        };
        if let Some(globe) = space.globes.get(soil.globe()) {
            let light = (sky.light_color.max_element() > 0.0).then_some(sky.light);
            soil.follow_sun(light, self.origin, eye, globe);
        }
    }
}
