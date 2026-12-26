use std::path::Path;
use std::sync::Arc;
use std::time::Instant;
use thrust_asset::AssetStore;
use thrust_core::{Error, Result};
use thrust_gpu::{Gpu, GpuConfig};
use thrust_render::{MaterialFlags, Renderer, RendererConfig};

fn start(store: &Arc<AssetStore>, features: MaterialFlags) -> Result<f32> {
    let mut gpu = Gpu::new(GpuConfig { validation: false }, None::<&thrust_platform::Window>)?;
    let config = RendererConfig {
        output: [640, 360],
        fixed_scale: Some(1.0),
        target_milliseconds: 100.0,
    };
    let begun = Instant::now();
    let _renderer = Renderer::prepare(&mut gpu, &config, store, features)?;
    gpu.finish_pipelines()?;
    let seconds = begun.elapsed().as_secs_f32();
    Ok(seconds)
}

fn main() -> Result<()> {
    let folder = Path::new(".cache/packed");
    std::fs::create_dir_all(folder).map_err(Error::wrap("packed.folder", folder.display()))?;
    let pack = folder.join("shaders.pak");
    let store = Arc::new(AssetStore::folder(folder, folder));
    let made = start(&store, MaterialFlags::TEXTURED)?;
    store.export(&pack)?;
    let size = std::fs::metadata(&pack)
        .map_err(Error::wrap("packed.size", pack.display()))?
        .len();
    let store = Arc::new(AssetStore::pack(&pack)?);
    let again = start(&store, MaterialFlags::TEXTURED)?;
    println!(
        "pack {:.1} MB, start {made:.2} s from sources, {again:.2} s from the pack",
        size as f32 / 1e6
    );
    match start(&store, MaterialFlags::TEXTURED | MaterialFlags::GLASS) {
        Ok(_) => Err(Error::new("packed.flags", "shaders without glass were accepted")),
        Err(error) => {
            println!("other flags are refused: {error}");
            Ok(())
        }
    }
}
