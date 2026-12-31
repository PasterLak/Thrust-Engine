use super::Renderer;
use crate::backend::Backend;
use crate::effects::Effects;
use crate::splats::SplatPlace;
use thrust_asset::Splats;
use thrust_core::Result;

impl<B: Backend> Renderer<B> {
    pub fn set_effects(&mut self, effects: Effects) {
        self.effects = effects.checked();
    }

    pub fn effects(&self) -> Effects {
        self.effects
    }
}

impl<B: Backend> Renderer<B> {
    pub fn add_splats(&mut self, splats: &Splats) -> Result<usize> {
        self.device.make_current()?;
        self.clouds.add(&self.device, splats)
    }

    pub fn place_splats(&mut self, index: usize, place: Option<SplatPlace>) -> Result<()> {
        self.clouds.place(index, place)
    }

    pub fn remove_splats(&mut self, index: usize) -> Result<()> {
        self.device.make_current()?;
        self.clouds.remove(&self.device, index)
    }
}
