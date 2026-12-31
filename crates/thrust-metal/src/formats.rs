use objc2_metal::MTLPixelFormat;
use thrust_asset::{TextureCoding, TextureKind};
use thrust_raster::backend::Pixels;

fn block(coding: TextureCoding, kind: TextureKind) -> MTLPixelFormat {
    match (coding, kind) {
        (TextureCoding::Plain, TextureKind::Color | TextureKind::ColorCutout) => {
            MTLPixelFormat::RGBA8Unorm_sRGB
        }
        (TextureCoding::Plain, _) => MTLPixelFormat::RGBA8Unorm,
        (TextureCoding::Etc2, TextureKind::Color) => MTLPixelFormat::ETC2_RGB8_sRGB,
        (TextureCoding::Etc2, TextureKind::ColorCutout) => MTLPixelFormat::EAC_RGBA8_sRGB,
        (TextureCoding::Etc2, TextureKind::Normal) => MTLPixelFormat::EAC_RG11Unorm,
        (TextureCoding::Etc2, TextureKind::Data) => MTLPixelFormat::ETC2_RGB8,
        (TextureCoding::Etc2, TextureKind::Height) => MTLPixelFormat::EAC_R11Unorm,
        (TextureCoding::Bc, TextureKind::Color) => MTLPixelFormat::BC1_RGBA_sRGB,
        (TextureCoding::Bc, TextureKind::ColorCutout) => MTLPixelFormat::BC3_RGBA_sRGB,
        (TextureCoding::Bc, TextureKind::Normal) => MTLPixelFormat::BC5_RGUnorm,
        (TextureCoding::Bc, TextureKind::Data) => MTLPixelFormat::BC1_RGBA,
        (TextureCoding::Bc, TextureKind::Height) => MTLPixelFormat::BC4_RUnorm,
    }
}

pub(crate) fn format(pixels: Pixels) -> MTLPixelFormat {
    match pixels {
        Pixels::Rgba8 => MTLPixelFormat::RGBA8Unorm,
        Pixels::Coverage => MTLPixelFormat::R8Unorm,
        Pixels::Rows => MTLPixelFormat::RGBA32Float,
        Pixels::Splats => MTLPixelFormat::RGBA32Uint,
        Pixels::Sky => MTLPixelFormat::RG11B10Float,
        Pixels::Bright => MTLPixelFormat::RGB9E5Float,
        Pixels::Cells => MTLPixelFormat::RGBA8Uint,
        Pixels::Depth16 => MTLPixelFormat::Depth16Unorm,
        Pixels::Depth24 => MTLPixelFormat::Depth32Float,
        Pixels::Material(coding, kind) => block(coding, kind),
    }
}

pub(crate) fn row_bytes(pixels: Pixels, width: u32) -> usize {
    match pixels {
        Pixels::Sky => width as usize * 4,
        Pixels::Material(TextureCoding::Bc | TextureCoding::Etc2, _) => pixels.level_bytes([width, 4], 0),
        _ => pixels.level_bytes([width, 1], 0),
    }
}

pub(crate) fn stored_bytes(pixels: Pixels, bytes: usize) -> usize {
    if pixels == Pixels::Sky { bytes / 3 } else { bytes }
}
