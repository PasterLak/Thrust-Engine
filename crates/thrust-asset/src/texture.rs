use crate::attached::{is_attached, open_blend, picture_bytes};
use crate::{AssetStore, etc2};
use image::imageops::{FilterType, resize};
use image::{ImageDecoder, ImageReader};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use thrust_core::{Error, Result, parallel};

const HEADER_BYTES: usize = 12;
const GLANCE: u32 = 16;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum TextureKind {
    Color,
    ColorCutout,
    Normal,
    Data,
    Height,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TextureCoding {
    Bc,
    Etc2,
    Plain,
}

impl TextureCoding {
    pub fn mip_bytes(self, kind: TextureKind, size: [u32; 2]) -> usize {
        match self {
            Self::Bc | Self::Etc2 => kind.mip_bytes(size),
            Self::Plain => size[0] as usize * size[1] as usize * 4,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct TextureJob {
    pub path: String,
    pub kind: TextureKind,
}

pub struct Texture {
    pub source: [u32; 2],
    pub size: [u32; 2],
    pub mips: u32,
    pub data: Vec<u8>,
}

impl TextureKind {
    pub fn mip_bytes(self, [width, height]: [u32; 2]) -> usize {
        let blocks = width.div_ceil(4) as usize * height.div_ceil(4) as usize;
        blocks
            * match self {
                Self::Color | Self::Data | Self::Height => 8,
                Self::ColorCutout | Self::Normal => 16,
            }
    }
}

pub fn load_textures(jobs: &[TextureJob], store: &AssetStore, limit: u32) -> Result<Vec<Texture>> {
    parallel::map(jobs, |job| load_texture(job, store, limit))
}

pub fn decode_heights(png: &[u8]) -> Result<([u32; 2], Vec<u16>)> {
    let picture = image::load_from_memory(png)
        .map_err(Error::wrap("asset.heights", "embedded"))?
        .into_luma16();
    Ok((picture.dimensions().into(), picture.into_raw()))
}

pub fn decode_picture(bytes: &[u8]) -> Result<([u32; 2], Vec<u8>)> {
    let picture = image::load_from_memory(bytes)
        .map_err(Error::wrap("asset.picture", "embedded"))?
        .into_rgba8();
    Ok((picture.dimensions().into(), picture.into_raw()))
}

fn parse(header: &[u8]) -> Option<([u32; 2], u32)> {
    let header: Vec<u32> = bytemuck::pod_collect_to_vec(header);
    let [width, height, mips] = *header.first_chunk()?;
    let valid = width > 0 && height > 0 && (1..=width.max(height).ilog2() + 1).contains(&mips);
    valid.then_some(([width, height], mips))
}

pub(crate) fn mip_count([width, height]: [u32; 2]) -> u32 {
    width.min(height).max(1).ilog2().saturating_sub(1).max(1)
}

fn skipped_mips([width, height]: [u32; 2], mips: u32, limit: u32) -> u32 {
    (0..mips - 1)
        .find(|mip| (width >> mip).max(height >> mip) <= limit)
        .unwrap_or(mips - 1)
}

pub(crate) fn shrink(size: [u32; 2], mip: u32) -> [u32; 2] {
    size.map(|side| (side >> mip).max(1))
}

pub fn load_texture(job: &TextureJob, store: &AssetStore, limit: u32) -> Result<Texture> {
    load_texture_as(job, store, limit, TextureCoding::Bc)
}

pub(crate) fn settings(job: &TextureJob, coding: TextureCoding) -> String {
    match coding {
        TextureCoding::Bc => format!("{:?}", job.kind),
        _ => format!("{:?} {coding:?}", job.kind),
    }
}

pub fn texture_size(job: &TextureJob, store: &AssetStore, coding: TextureCoding) -> Result<[u32; 2]> {
    if !store.is_pack() {
        return load_texture_as(job, store, GLANCE, coding).map(|texture| texture.source);
    }
    let header = store.packed_start::<HEADER_BYTES>(&job.path, &settings(job, coding))?;
    let damaged = || Error::new("asset.cache", format!("{} is damaged", job.path));
    parse(&header).map(|(size, _)| size).ok_or_else(damaged)
}

pub fn load_texture_as(
    job: &TextureJob,
    store: &AssetStore,
    limit: u32,
    coding: TextureCoding,
) -> Result<Texture> {
    let skip = |header: &[u8]| {
        let (size, mips) = parse(header)?;
        let hidden = 0..skipped_mips(size, mips, limit);
        Some(
            hidden
                .map(|mip| coding.mip_bytes(job.kind, shrink(size, mip)))
                .sum(),
        )
    };
    let mut data = store.cooked_part(&job.path, &settings(job, coding), HEADER_BYTES, skip, |path| {
        cook(path, job.kind, coding)
    })?;
    let damaged = || Error::new("asset.cache", format!("{} is damaged", job.path));
    let (source, mips) = data.get(..HEADER_BYTES).and_then(parse).ok_or_else(damaged)?;
    data.drain(..HEADER_BYTES);
    let first = skipped_mips(source, mips, limit);
    Ok(Texture {
        source,
        size: shrink(source, first),
        mips: mips - first,
        data,
    })
}

pub(crate) fn cooked_texture(
    job: &TextureJob,
    store: &AssetStore,
    limit: u32,
    coding: TextureCoding,
) -> Result<Vec<u8>> {
    let texture = load_texture_as(job, store, limit, coding)?;
    let header = [texture.size[0], texture.size[1], texture.mips];
    Ok([bytemuck::cast_slice(&header), &texture.data].concat())
}

pub fn mean_color(job: &TextureJob, store: &AssetStore) -> Result<[f32; 3]> {
    let texture = load_texture(job, store, GLANCE)?;
    let bytes = job.kind.mip_bytes([4, 4]);
    let blocks = &texture.data[..job.kind.mip_bytes(texture.size).min(texture.data.len())];
    let mut sum = [0.0f32; 3];
    let mut ends = 0.0f32;
    for block in blocks.chunks_exact(bytes) {
        let color = &block[bytes - 8..];
        for end in color[..4].as_chunks::<2>().0 {
            let packed = u16::from_le_bytes(*end);
            let sides = [
                f32::from(packed >> 11) / 31.0,
                f32::from(packed >> 5 & 63) / 63.0,
                f32::from(packed & 31) / 31.0,
            ];
            for (sum, side) in sum.iter_mut().zip(sides) {
                *sum += side.powf(2.2);
            }
            ends += 1.0;
        }
    }
    Ok(sum.map(|sum| sum / ends.max(1.0)))
}

pub(crate) fn alpha_path(albedo: &Path) -> PathBuf {
    albedo.with_extension("alpha.png")
}

fn has_mask_beside(albedo: &Path) -> bool {
    !is_attached(albedo) && alpha_path(albedo).is_file()
}

fn reader(bytes: &[u8]) -> Option<ImageReader<Cursor<&[u8]>>> {
    ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()
}

pub(crate) fn has_holes(albedo: &Path, mode: gltf::material::AlphaMode) -> bool {
    let own = || {
        let bytes = picture_bytes(albedo).ok()?;
        let decoder = reader(&bytes)?.into_decoder().ok()?;
        Some(decoder.color_type().has_alpha())
    };
    match mode {
        gltf::material::AlphaMode::Opaque => false,
        gltf::material::AlphaMode::Blend => has_mask_beside(albedo),
        gltf::material::AlphaMode::Mask => has_mask_beside(albedo) || own().unwrap_or(false),
    }
}

fn open(path: &Path) -> Result<image::DynamicImage> {
    if let Some(blend) = open_blend(path, open) {
        return blend;
    }
    if !is_attached(path) {
        return image::open(path).map_err(Error::wrap("asset.image", path.display()));
    }
    image::load_from_memory(&picture_bytes(path)?).map_err(Error::wrap("asset.image", path.display()))
}

fn fitting(side: u32) -> u32 {
    let above = side.next_power_of_two().max(4);
    if side * 5 < above * 4 { above / 2 } else { above }.max(4)
}

fn cook(path: &Path, kind: TextureKind, coding: TextureCoding) -> Result<Vec<u8>> {
    let picture = open(path)?;
    let own_mask = picture.color().has_alpha() && !has_mask_beside(path);
    let mut image = picture.into_rgba8();
    if kind == TextureKind::ColorCutout && !own_mask {
        let mask = open(&alpha_path(path))?.to_luma8();
        if mask.dimensions() != image.dimensions() {
            return Err(Error::new(
                "asset.image",
                format!("{}: alpha size differs", path.display()),
            ));
        }
        for (pixel, alpha) in image.pixels_mut().zip(mask.pixels()) {
            pixel.0[3] = alpha.0[0];
        }
    }
    let (width, height) = (fitting(image.width()), fitting(image.height()));
    if (width, height) != image.dimensions() {
        image = resize(&image, width, height, FilterType::Triangle);
    }
    let mips = mip_count([width, height]);
    let mut output = Vec::new();
    output.extend_from_slice(bytemuck::cast_slice(&[width, height, mips]));
    let format = match kind {
        TextureKind::Color | TextureKind::Data => texpresso::Format::Bc1,
        TextureKind::ColorCutout => texpresso::Format::Bc3,
        TextureKind::Normal => texpresso::Format::Bc5,
        TextureKind::Height => texpresso::Format::Bc4,
    };
    let params = texpresso::Params {
        algorithm: texpresso::Algorithm::RangeFit,
        ..Default::default()
    };
    let mut level = image.into_raw();
    let (mut width, mut height) = (width as usize, height as usize);
    for mip in 0..mips {
        if mip > 0 {
            level = halve(&level, width, height, kind);
            (width, height) = (width / 2, height / 2);
        }
        match coding {
            TextureCoding::Bc => {
                let start = output.len();
                output.resize(start + format.compressed_size(width, height), 0);
                format.compress(&level, width, height, params, &mut output[start..]);
            }
            TextureCoding::Etc2 => etc2::encode(&level, [width, height], kind, &mut output),
            TextureCoding::Plain => output.extend_from_slice(&level),
        }
    }
    Ok(output)
}

fn halve(source: &[u8], width: usize, height: usize, kind: TextureKind) -> Vec<u8> {
    let color = matches!(kind, TextureKind::Color | TextureKind::ColorCutout);
    let mut result = Vec::with_capacity(source.len() / 4);
    for y in 0..height / 2 {
        for x in 0..width / 2 {
            let at = |dx: usize, dy: usize| ((y * 2 + dy) * width + x * 2 + dx) * 4;
            let texels = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
            let alphas = texels.map(|texel| f32::from(source[texel + 3]).max(1.0));
            let total: f32 = alphas.iter().sum();
            for channel in 0..3 {
                let mut sum = 0.0;
                for (texel, alpha) in texels.iter().zip(alphas) {
                    let value = f32::from(source[texel + channel]);
                    sum += alpha * if color { value * value } else { value };
                }
                let mean = sum / total;
                result.push(if color { mean.sqrt() } else { mean }.round() as u8);
            }
            let alpha = texels
                .iter()
                .map(|texel| u32::from(source[texel + 3]))
                .sum::<u32>();
            result.push((alpha / 4) as u8);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_limit_skips_only_the_larger_mips() {
        assert_eq!(skipped_mips([1024, 1024], 9, 128), 3);
        assert_eq!(skipped_mips([1024, 512], 8, 1024), 0);
        assert_eq!(skipped_mips([64, 64], 5, 1), 4);
        assert_eq!(parse(bytemuck::cast_slice(&[0u32, 4, 1])), None);
        assert_eq!(TextureKind::Normal.mip_bytes([6, 4]), 32);
    }

    #[test]
    fn odd_sizes_are_cooked_to_a_near_power_of_two() {
        assert_eq!(
            [1024, 985, 1071, 1553, 1700, 3].map(fitting),
            [1024, 1024, 1024, 1024, 2048, 4]
        );
    }

    #[test]
    fn halving_keeps_flat_color_and_ignores_transparent_texels() {
        let flat = [90, 120, 200, 255].repeat(16);
        assert_eq!(
            halve(&flat, 4, 4, TextureKind::Color),
            [90, 120, 200, 255].repeat(4)
        );
        let mut mixed = [200, 200, 200, 255].repeat(4);
        mixed[4..8].copy_from_slice(&[0, 0, 0, 0]);
        let result = halve(&mixed, 2, 2, TextureKind::ColorCutout);
        assert!(result[0] > 190);
    }

    #[test]
    #[ignore = "timing"]
    fn sizes_from_a_pack() {
        let root = std::env::temp_dir().join(format!("thrust-sizes-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let store = AssetStore::folder(&root, &root.join("cache"));
        let jobs: Vec<_> = (0..24)
            .map(|index| TextureJob {
                path: format!("{index}.png"),
                kind: TextureKind::Color,
            })
            .collect();
        parallel::map(&jobs, |job| {
            let wave =
                |x: u32, y: u32| ((x * y / 64) ^ (x.wrapping_mul(y).wrapping_mul(2_654_435_761) >> 27)) as u8;
            let picture = image::RgbaImage::from_fn(2048, 2048, |x, y| {
                image::Rgba([wave(x, y), wave(y, x + 9), wave(x + 5, y), 255])
            });
            picture
                .save(root.join(&job.path))
                .map_err(Error::wrap("test", "save"))?;
            load_texture(job, &store, 2048).map(|_| ())
        })
        .unwrap();
        store.export(&root.join("all.pak")).unwrap();
        let pack = AssetStore::pack(&root.join("all.pak")).unwrap();
        for _ in 0..5 {
            let start = std::time::Instant::now();
            let old = parallel::map(&jobs, |job| load_texture(job, &pack, GLANCE)).unwrap();
            let middle = std::time::Instant::now();
            let new = parallel::map(&jobs, |job| texture_size(job, &pack, TextureCoding::Bc)).unwrap();
            let end = middle.elapsed();
            assert!(old.iter().map(|texture| texture.source).eq(new));
            println!("whole textures {:?}, only headers {end:?}", middle - start);
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_damaged_picture_does_no_harm() {
        let path = std::env::temp_dir().join(format!("thrust-hurt-{}.png", std::process::id()));
        crate::save_png(&path, [8, 8], &[90; 256]).unwrap();
        let png = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        thrust_counting::harm(&png, 5000, 1 << 29, |bytes| {
            let _ = decode_picture(bytes);
            let _ = decode_heights(bytes);
        });
    }
}
