use thrust_asset::{TextureCoding, TextureKind};
use thrust_raster::Quality;
use thrust_raster::backend::Pixels;

pub(crate) const PICTURE: &str = "rgba8unorm";
pub(crate) const DEPTH: &str = "depth32float";

fn block(coding: TextureCoding, kind: TextureKind) -> &'static str {
    match (coding, kind) {
        (TextureCoding::Plain, TextureKind::Color | TextureKind::ColorCutout) => "rgba8unorm-srgb",
        (TextureCoding::Plain, _) => "rgba8unorm",
        (TextureCoding::Etc2, TextureKind::Color) => "etc2-rgb8unorm-srgb",
        (TextureCoding::Etc2, TextureKind::ColorCutout) => "etc2-rgba8unorm-srgb",
        (TextureCoding::Etc2, TextureKind::Normal) => "eac-rg11unorm",
        (TextureCoding::Etc2, TextureKind::Data) => "etc2-rgb8unorm",
        (TextureCoding::Etc2, TextureKind::Height) => "eac-r11unorm",
        (TextureCoding::Bc, TextureKind::Color) => "bc1-rgba-unorm-srgb",
        (TextureCoding::Bc, TextureKind::ColorCutout) => "bc3-rgba-unorm-srgb",
        (TextureCoding::Bc, TextureKind::Normal) => "bc5-rg-unorm",
        (TextureCoding::Bc, TextureKind::Data) => "bc1-rgba-unorm",
        (TextureCoding::Bc, TextureKind::Height) => "bc4-r-unorm",
    }
}

pub(crate) fn format(pixels: Pixels) -> &'static str {
    match pixels {
        Pixels::Rgba8 => "rgba8unorm",
        Pixels::Coverage => "r8unorm",
        Pixels::Rows => "rgba32float",
        Pixels::Splats => "rgba32uint",
        Pixels::Sky => "rg11b10ufloat",
        Pixels::Bright => "rgb9e5ufloat",
        Pixels::Cells => "rgba8uint",
        Pixels::Depth16 => "depth16unorm",
        Pixels::Depth24 => "depth32float",
        Pixels::Material(coding, kind) => block(coding, kind),
    }
}

pub(crate) fn shadow_format(quality: &Quality) -> &'static str {
    if quality.shadow_side > 1024 {
        DEPTH
    } else {
        "depth16unorm"
    }
}

pub(crate) fn is_blocks(pixels: Pixels) -> bool {
    matches!(
        pixels,
        Pixels::Material(TextureCoding::Bc | TextureCoding::Etc2, _)
    )
}

pub(crate) fn row_bytes(pixels: Pixels, width: u32) -> usize {
    match pixels {
        Pixels::Sky => width as usize * 4,
        _ if is_blocks(pixels) => pixels.level_bytes([width, 4], 0),
        _ => pixels.level_bytes([width, 1], 0),
    }
}
