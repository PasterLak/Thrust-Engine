#[path = "../../thrust-gl/examples/support/scene.rs"]
#[allow(dead_code)]
mod scene;

use std::path::Path;
use thrust_asset::{AssetStore, TextureCoding};
use thrust_core::{Error, Result};
use thrust_raster::{Quality, cook_textures};

fn main() -> Result<()> {
    let path = std::env::args().nth(1);
    let path = path.ok_or_else(|| Error::new("example.usage", "cook_village <file>"))?;
    let path = Path::new(&path);
    let folder = path.with_extension("parts");
    std::fs::create_dir_all(&folder).map_err(Error::wrap("example.cache", folder.display()))?;
    scene::write_textures(&folder)?;
    let store = AssetStore::folder(&folder, &folder);
    let materials = scene::village(0, 0).materials;
    let count = cook_textures(
        &materials,
        Quality::phone().normal_maps,
        TextureCoding::Etc2,
        &store,
    )?;
    store.export(path)?;
    println!("{count} textures in {}", path.display());
    Ok(())
}
