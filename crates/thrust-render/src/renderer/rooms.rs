use super::shaders::Shader;
use super::{Renderer, RendererConfig};
use crate::Interior;
use crate::interior::Rooms;
use crate::place::Place;
use thrust_asset::AssetStore;
use thrust_core::Result;
use thrust_core::math::Affine3A;
use thrust_gpu::Gpu;
use thrust_scene::InstanceId;

impl Renderer {
    pub fn for_interior(
        gpu: &mut Gpu,
        config: &RendererConfig,
        store: &AssetStore,
        interior: Interior,
    ) -> Result<Self> {
        let mut renderer = Self::build(gpu, config, store, Place::Rooms)?;
        renderer.rooms = Some(Rooms::new(interior));
        Ok(renderer)
    }

    pub fn set_interior(&mut self, interior: Interior) {
        if let Some(rooms) = &mut self.rooms {
            rooms.interior = interior;
        }
    }

    pub fn hold(&mut self, instance: InstanceId, transform: Affine3A) {
        if let Some(scene) = &mut self.scene {
            scene.guides.hold(instance.0, transform);
        }
        if let Some(rooms) = &mut self.rooms {
            rooms.shadows.place(instance.0, None);
        }
    }

    pub(super) fn confined(&self) -> bool {
        self.studio.is_some() || self.rooms.is_some()
    }

    pub(super) fn placed(&self, shader: Shader) -> Shader {
        match shader {
            _ if self.rooms.is_none() => shader,
            Shader::Gbuffer => Shader::InteriorGbuffer,
            Shader::Lighting => Shader::InteriorLighting,
            Shader::Compose => Shader::InteriorCompose,
            other => other,
        }
    }
}
