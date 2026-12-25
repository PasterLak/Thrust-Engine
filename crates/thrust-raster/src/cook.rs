use crate::materials::jobs;
use std::collections::HashSet;
use thrust_asset::{AssetStore, TextureCoding, load_texture_as};
use thrust_core::{Result, parallel};
use thrust_scene::Material;

const GLANCE: u32 = 16;

pub fn cook_textures(
    materials: &[Material],
    normal_maps: bool,
    coding: TextureCoding,
    store: &AssetStore,
) -> Result<usize> {
    let wanted: HashSet<_> = materials
        .iter()
        .flat_map(|material| jobs(material, normal_maps))
        .flatten()
        .collect();
    let wanted: Vec<_> = wanted.into_iter().collect();
    parallel::map(&wanted, |job| load_texture_as(job, store, GLANCE, coding))?;
    Ok(wanted.len())
}
