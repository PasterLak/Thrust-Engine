use thrust_asset::{TextureCoding, TextureKind};
use thrust_raster::backend::Pixels;

pub(crate) struct Form {
    pub internal: u32,
    pub format: u32,
    pub kind: u32,
    pub compressed: bool,
}

pub struct Texture {
    pub(crate) raw: glow::Texture,
    pub(crate) target: u32,
    pub(crate) pixels: Pixels,
    pub(crate) size: [u32; 2],
    pub(crate) bytes: usize,
}

impl Texture {
    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn number(&self) -> u32 {
        self.raw.0.get()
    }

    #[cfg(target_family = "wasm")]
    pub(crate) fn number(&self) -> u32 {
        0
    }
}

fn block(coding: TextureCoding, kind: TextureKind) -> u32 {
    match (coding, kind) {
        (TextureCoding::Etc2, TextureKind::Color) => glow::COMPRESSED_SRGB8_ETC2,
        (TextureCoding::Etc2, TextureKind::ColorCutout) => glow::COMPRESSED_SRGB8_ALPHA8_ETC2_EAC,
        (TextureCoding::Etc2, TextureKind::Normal) => glow::COMPRESSED_RG11_EAC,
        (TextureCoding::Etc2, TextureKind::Data) => glow::COMPRESSED_RGB8_ETC2,
        (TextureCoding::Etc2, TextureKind::Height) => glow::COMPRESSED_R11_EAC,
        (_, TextureKind::Color) => glow::COMPRESSED_SRGB_S3TC_DXT1_EXT,
        (_, TextureKind::ColorCutout) => glow::COMPRESSED_SRGB_ALPHA_S3TC_DXT5_EXT,
        (_, TextureKind::Normal) => glow::COMPRESSED_RG_RGTC2,
        (_, TextureKind::Data) => glow::COMPRESSED_RGB_S3TC_DXT1_EXT,
        (_, TextureKind::Height) => glow::COMPRESSED_RED_RGTC1,
    }
}

pub(crate) fn form(pixels: Pixels) -> Form {
    let plain = |internal, format, kind| Form {
        internal,
        format,
        kind,
        compressed: false,
    };
    match pixels {
        Pixels::Rgba8 => plain(glow::RGBA8, glow::RGBA, glow::UNSIGNED_BYTE),
        Pixels::Coverage => plain(glow::R8, glow::RED, glow::UNSIGNED_BYTE),
        Pixels::Rows => plain(glow::RGBA32F, glow::RGBA, glow::FLOAT),
        Pixels::Splats => plain(glow::RGBA32UI, glow::RGBA_INTEGER, glow::UNSIGNED_INT),
        Pixels::Sky => plain(glow::R11F_G11F_B10F, glow::RGB, glow::FLOAT),
        Pixels::Bright => plain(glow::RGB9_E5, glow::RGB, glow::UNSIGNED_INT_5_9_9_9_REV),
        Pixels::Cells => plain(glow::RGBA8UI, glow::RGBA_INTEGER, glow::UNSIGNED_BYTE),
        Pixels::Depth16 => plain(
            glow::DEPTH_COMPONENT16,
            glow::DEPTH_COMPONENT,
            glow::UNSIGNED_SHORT,
        ),
        Pixels::Depth24 => plain(glow::DEPTH_COMPONENT24, glow::DEPTH_COMPONENT, glow::UNSIGNED_INT),
        Pixels::Material(TextureCoding::Plain, TextureKind::Color | TextureKind::ColorCutout) => {
            plain(glow::SRGB8_ALPHA8, glow::RGBA, glow::UNSIGNED_BYTE)
        }
        Pixels::Material(TextureCoding::Plain, _) => plain(glow::RGBA8, glow::RGBA, glow::UNSIGNED_BYTE),
        Pixels::Material(coding, kind) => Form {
            internal: block(coding, kind),
            format: 0,
            kind: 0,
            compressed: true,
        },
    }
}
