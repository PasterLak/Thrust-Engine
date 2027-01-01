use crate::attached::{Blend, local_path, picture_name};
use crate::texture::has_holes;
use std::path::Path;

#[derive(Clone, Debug)]
pub struct MaterialSource {
    pub name: String,
    pub albedo: Option<String>,
    pub normal: Option<String>,
    pub arm: Option<String>,
    pub cutout: bool,
    pub transparent: bool,
    pub color: [f32; 3],
    pub roughness: f32,
    pub metal: f32,
    pub emissive: [f32; 3],
}

fn holds_occlusion(picture: &gltf::Image<'_>) -> bool {
    let uri = match picture.source() {
        gltf::image::Source::Uri { uri, .. } if !uri.starts_with("data:") && !uri.contains('#') => uri,
        _ => "",
    };
    [uri, picture.name().unwrap_or("")].iter().any(|name| {
        let name = name.to_ascii_lowercase();
        let mut words = name.split(|letter: char| !letter.is_ascii_alphanumeric());
        name.contains("occlusion") || words.any(|word| word == "arm" || word == "orm")
    })
}

fn surface_map(
    material: &gltf::Material<'_>,
    file: &str,
    path: impl Fn(gltf::Texture<'_>) -> String,
) -> Option<String> {
    let surface = material.pbr_metallic_roughness().metallic_roughness_texture();
    let occlusion = material.occlusion_texture().filter(|info| info.tex_coord() == 0);
    let strength = occlusion.as_ref().map_or(1.0, |info| info.strength());
    let percent = (strength.clamp(0.0, 1.0) * 100.0).round() as u8;
    let blend = Blend {
        surface: surface.as_ref().map(|info| info.texture().source().index()),
        occlusion: occlusion.as_ref().map(|info| info.texture().source().index()),
        percent,
    };
    blend.surface.or(blend.occlusion)?;
    if let Some(info) = surface {
        let picture = info.texture().source();
        let ready = match blend.occlusion {
            Some(index) => index == picture.index() && percent == 100,
            None => material.occlusion_texture().is_none() && holds_occlusion(&picture),
        };
        if ready || file.is_empty() {
            return Some(path(info.texture()));
        }
    }
    (!file.is_empty()).then(|| blend.name(file))
}

pub(crate) fn read_material(material: &gltf::Material<'_>, file: &str) -> MaterialSource {
    let path = |texture: gltf::Texture<'_>| {
        let picture = texture.source();
        match picture.source() {
            gltf::image::Source::Uri { uri, .. } if !uri.starts_with("data:") => local_path(uri),
            _ => picture_name(file, picture.index()),
        }
    };
    let surface = material.pbr_metallic_roughness();
    let name = material.name().unwrap_or("").to_owned();
    let [red, green, blue, _] = surface.base_color_factor();
    let glow = match material.emissive_texture() {
        Some(_) => 0.0,
        None => material.emissive_strength().unwrap_or(1.0),
    };
    MaterialSource {
        cutout: false,
        transparent: name.ends_with("_glass"),
        albedo: surface.base_color_texture().map(|info| path(info.texture())),
        normal: material.normal_texture().map(|info| path(info.texture())),
        arm: surface_map(material, file, path),
        color: [red, green, blue],
        roughness: surface.roughness_factor(),
        metal: surface.metallic_factor(),
        emissive: material.emissive_factor().map(|part| part * glow),
        name,
    }
}

pub(crate) fn is_cutout(material: &gltf::Material<'_>, found: &MaterialSource, folder: &Path) -> bool {
    let albedo = found.albedo.as_ref().filter(|_| !found.transparent);
    albedo.is_some_and(|albedo| has_holes(&folder.join(albedo), material.alpha_mode()))
}

pub(crate) fn is_twig(material: &MaterialSource) -> bool {
    material.name.ends_with("twig") || material.name.ends_with("twigs")
}
