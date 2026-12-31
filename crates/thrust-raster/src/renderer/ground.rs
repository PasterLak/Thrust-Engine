use super::Renderer;
use crate::backend::Backend;
use thrust_core::Result;
use thrust_core::math::Vec3;
use thrust_scene::Sky;

impl<B: Backend> Renderer<B> {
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
