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

fn small_float(value: f32, digits: u32) -> u32 {
    let largest = (31 << digits) - 1;
    if value.is_nan() || value <= 0.0 {
        return 0;
    }
    let bits = value.to_bits();
    let power = (bits >> 23) as i32 - 112;
    if power <= 0 {
        return (value * (1u32 << (14 + digits)) as f32).round() as u32;
    }
    if power >= 31 {
        return largest;
    }
    let shift = 23 - digits;
    let kept = (power as u32) << 23 | bits & 0x007f_ffff;
    ((kept + (1 << (shift - 1))) >> shift).min(largest)
}

pub(crate) fn pack_color([red, green, blue]: [f32; 3]) -> u32 {
    small_float(red, 6) | small_float(green, 6) << 11 | small_float(blue, 5) << 22
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unpack(bits: u32, digits: u32) -> f32 {
        let (power, rest) = (bits >> digits, bits & ((1 << digits) - 1));
        let part = rest as f32 / (1 << digits) as f32;
        if power == 0 {
            part * 2f32.powi(-14)
        } else {
            (1.0 + part) * 2f32.powi(power as i32 - 15)
        }
    }

    #[test]
    fn packed_colors_stay_close() {
        for step in 0..2000 {
            let value = 2f32.powf(step as f32 * 0.014 - 13.5);
            let packed = pack_color([value; 3]);
            let parts = [(packed & 0x7ff, 6), (packed >> 11 & 0x7ff, 6), (packed >> 22, 5)];
            for (bits, digits) in parts {
                let away = (unpack(bits, digits) - value).abs() / value;
                assert!(away <= 0.51 / (1 << digits) as f32, "{value} moved by {away}");
            }
        }
    }

    #[test]
    fn odd_colors_are_safe() {
        assert_eq!(pack_color([0.0, -1.0, f32::NAN]), 0);
        assert_eq!(pack_color([f32::INFINITY, 1e9, 65_000.0]) & 0x7ff, (31 << 6) - 1);
        assert_eq!(small_float(2f32.powi(-15), 6), 32);
    }
}
