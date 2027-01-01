use super::pipelines::Pipelines;
use super::shaders::PIPELINE_FILE;
use super::{Renderer, RendererConfig};
use crate::place::Place;
use crate::scene::MaterialFlags;
use std::sync::Arc;
use thrust_asset::AssetStore;
use thrust_core::{Error, Result};
use thrust_gpu::Gpu;
use thrust_scene::{MaterialId, SceneDesc, SurfaceShader};

impl Renderer {
    pub fn for_scene(
        gpu: &mut Gpu,
        config: &RendererConfig,
        store: &Arc<AssetStore>,
        desc: &SceneDesc,
    ) -> Result<Self> {
        let mut renderer = Self::prepare(gpu, config, store, MaterialFlags::needs(desc))?;
        gpu.finish_pipelines()?;
        renderer.load_scene(gpu, desc, store)?;
        Ok(renderer)
    }

    pub fn with_surfaces(
        gpu: &mut Gpu,
        config: &RendererConfig,
        store: &Arc<AssetStore>,
        features: MaterialFlags,
        shaders: &[SurfaceShader],
    ) -> Result<Self> {
        if !gpu.has_pipeline_cache() {
            gpu.load_pipeline_cache(&store.side_file(PIPELINE_FILE))?;
        }
        let pipelines = Pipelines::prepare(gpu, store, Place::World, features, shaders)?;
        Self::assemble(gpu, config, pipelines)
    }

    pub fn dress(&mut self, material: MaterialId, shader: Option<usize>, values: [f32; 8]) -> Result<()> {
        if shader.is_some_and(|shader| shader >= self.pipelines.looks) {
            return Err(Error::new("render.shader", "unknown surface shader"));
        }
        let dresses = self.scene.as_mut().and_then(|scene| scene.dresses.as_mut());
        match dresses {
            Some(dresses) => dresses.set(material.0, shader.map_or(0, |shader| shader as u32 + 1), values),
            None if shader.is_none() => Ok(()),
            None => Err(Error::new("render.scene", "load a scene first")),
        }
    }
}
