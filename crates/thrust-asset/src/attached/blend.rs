use super::{inside_name, picture_name};
use crate::scene_file::open_gltf;
use image::imageops::{FilterType, resize};
use image::{DynamicImage, RgbaImage};
use std::path::{Path, PathBuf};
use thrust_core::{Error, Result};

const MARK: &str = "arm";
const NONE: &str = "x";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Blend {
    pub surface: Option<usize>,
    pub occlusion: Option<usize>,
    pub percent: u8,
}

impl Blend {
    pub fn name(self, model: &str) -> String {
        let text = |index: Option<usize>| index.map_or(NONE.to_owned(), |index| index.to_string());
        let (surface, occlusion) = (text(self.surface), text(self.occlusion));
        format!("{model}#{MARK}{surface}-{occlusion}-{}", self.percent)
    }

    pub fn parse(part: &str) -> Option<Self> {
        let mut parts = part.strip_prefix(MARK)?.split('-');
        let mut index = || match parts.next()? {
            NONE => Some(None),
            digits => digits.parse().ok().map(Some),
        };
        let (surface, occlusion) = (index()?, index()?);
        let percent = parts.next()?.parse().ok().filter(|percent| *percent <= 100)?;
        let whole = parts.next().is_none() && surface.or(occlusion).is_some();
        whole.then_some(Self {
            surface,
            occlusion,
            percent,
        })
    }

    fn of(path: &Path) -> Option<(PathBuf, Self)> {
        let (model, part) = inside_name(path)?;
        Some((model, Self::parse(part)?))
    }
}

pub(crate) fn blend_pictures(path: &Path) -> Vec<PathBuf> {
    let Some((model, blend)) = Blend::of(path) else {
        return Vec::new();
    };
    let Ok(document) = open_gltf(&model) else {
        return Vec::new();
    };
    let folder = model.parent().unwrap_or(Path::new("."));
    let chosen = [blend.surface, blend.occlusion].into_iter().flatten();
    chosen
        .filter_map(|index| match document.images().nth(index)?.source() {
            gltf::image::Source::Uri { uri, .. } if !uri.starts_with("data:") => {
                Some(folder.join(super::local_path(uri)))
            }
            _ => None,
        })
        .collect()
}

pub(crate) fn open_blend(
    path: &Path,
    open: impl Fn(&Path) -> Result<DynamicImage>,
) -> Option<Result<DynamicImage>> {
    let (model, blend) = Blend::of(path)?;
    let file = model.file_name()?.to_str()?;
    let picture = |index: Option<usize>| {
        let index = index?;
        Some(open(&model.with_file_name(picture_name(file, index))).map(DynamicImage::into_rgba8))
    };
    let (surface, occlusion) = (picture(blend.surface), picture(blend.occlusion));
    Some(mixed(surface, occlusion, blend.percent, path))
}

fn mixed(
    surface: Option<Result<RgbaImage>>,
    occlusion: Option<Result<RgbaImage>>,
    percent: u8,
    path: &Path,
) -> Result<DynamicImage> {
    let (surface, occlusion) = (surface.transpose()?, occlusion.transpose()?);
    let size = surface.as_ref().or(occlusion.as_ref()).map(RgbaImage::dimensions);
    let (width, height) =
        size.ok_or_else(|| Error::new("asset.image", format!("{} names no picture", path.display())))?;
    let occlusion = occlusion.map(|picture| match picture.dimensions() == (width, height) {
        true => picture,
        false => resize(&picture, width, height, FilterType::Triangle),
    });
    let mut result = surface.unwrap_or_else(|| RgbaImage::from_pixel(width, height, image::Rgba([255; 4])));
    for (x, y, pixel) in result.enumerate_pixels_mut() {
        let open = occlusion
            .as_ref()
            .map_or(255, |picture| picture.get_pixel(x, y).0[0]);
        let shade = u32::from(255 - open) * u32::from(percent);
        pixel.0[0] = 255 - ((shade + 50) / 100) as u8;
        pixel.0[3] = 255;
    }
    Ok(DynamicImage::ImageRgba8(result))
}
