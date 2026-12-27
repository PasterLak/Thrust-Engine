use super::Renderer;
use crate::backdrops::Shown;
use crate::backend::Backend;
use crate::effects::Effects;
use crate::splats::SplatPlace;
use thrust_asset::{Backdrop, Splats};
use thrust_core::Result;

impl<B: Backend> Renderer<B> {
    pub fn set_effects(&mut self, effects: Effects) {
        self.effects = effects.checked();
    }

    pub fn effects(&self) -> Effects {
        self.effects
    }

    pub fn set_backdrop(&mut self, backdrop: Option<&Backdrop>) -> Result<()> {
        self.device.make_current()?;
        let shown = backdrop
            .map(|backdrop| Shown::new(&self.device, backdrop))
            .transpose()?;
        if let Some(old) = std::mem::replace(&mut self.backdrop, shown) {
            self.device.delete_texture(old.texture);
        }
        self.sky.forget();
        self.device.check("set backdrop")
    }

    pub fn turn_backdrop(&mut self, turn: f32, strength: f32) {
        if let Some(backdrop) = &mut self.backdrop {
            backdrop.turn = turn;
            backdrop.strength = strength.max(0.0);
        }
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
