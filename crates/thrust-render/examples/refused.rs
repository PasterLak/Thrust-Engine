use std::path::Path;
use std::sync::Arc;
use thrust_asset::{AssetStore, Mesh};
use thrust_core::math::Affine3A;
use thrust_core::{Error, Result};
use thrust_gpu::{Gpu, GpuConfig};
use thrust_render::{
    Instance, Material, MaterialFlags, MaterialId, MeshId, Motion, Renderer, RendererConfig, SceneDesc,
    SceneMesh, Visibility,
};

fn scene(picture: Option<&str>, mesh: usize) -> SceneDesc {
    let mut part = Mesh {
        vertices: vec![Default::default(); 3],
        indices: vec![0, 1, 2],
    };
    part.vertices[1].position = [1.0, 0.0, 0.0];
    part.vertices[2].position = [0.0, 1.0, 0.0];
    SceneDesc {
        materials: vec![Material {
            albedo: picture.map(Into::into),
            ..Material::default()
        }],
        meshes: vec![SceneMesh {
            parts: vec![(MaterialId(0), part)],
            flexible: false,
        }],
        instances: vec![Instance {
            mesh: MeshId(mesh),
            transform: Affine3A::IDENTITY,
            visibility: Visibility::Solid,
            motion: Motion::Still,
        }],
        ..SceneDesc::default()
    }
}

fn main() -> Result<()> {
    let folder = Path::new(".cache/refused");
    std::fs::create_dir_all(folder).map_err(Error::wrap("refused.folder", folder.display()))?;
    let store = Arc::new(AssetStore::folder(folder, folder));
    let mut gpu = Gpu::new(GpuConfig { validation: true }, None::<&thrust_platform::Window>)?;
    let config = RendererConfig {
        output: [640, 360],
        target_milliseconds: 100.0,
        fixed_scale: Some(1.0),
    };
    let mut renderer = Renderer::prepare(&mut gpu, &config, &store, MaterialFlags::TEXTURED)?;
    gpu.finish_pipelines()?;
    for (picture, mesh) in [(Some("missing.png"), 0), (None, 7)] {
        match renderer.load_scene(&mut gpu, &scene(picture, mesh), &store) {
            Ok(_) => return Err(Error::new("refused.scene", "a broken scene was accepted")),
            Err(error) => println!("refused: {error}"),
        }
    }
    let stats = renderer.load_scene(&mut gpu, &scene(None, 0), &store)?;
    println!("a whole scene still loads: {} triangle", stats.unique_triangles);
    Ok(())
}
