use crate::metal::commands::Commands;
use crate::metal::device::Gpu;
use crate::types::{MeshPipeline, Overlay, PipelineId, Raster};
use thrust_core::{Error, Result};

fn missing() -> Error {
    Error::new("gpu.mesh_shader", "mesh shaders are not supported on Metal yet")
}

impl Gpu {
    pub fn create_mesh_pipeline(&mut self, _: &MeshPipeline<'_>) -> Result<PipelineId> {
        Err(missing())
    }

    pub fn replace_mesh_pipeline(&mut self, _: PipelineId, _: &MeshPipeline<'_>) -> Result<()> {
        Err(missing())
    }
}

impl Commands<'_> {
    pub fn draw_over(&mut self, _: &Overlay<'_>) -> Result<()> {
        Err(missing())
    }

    pub fn raster(&mut self, _: &Raster<'_>) -> Result<()> {
        Err(missing())
    }
}
