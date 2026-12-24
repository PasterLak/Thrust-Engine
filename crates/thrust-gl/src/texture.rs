use thrust_asset::{TextureCoding, TextureKind};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pixels {
    Rgba8,
    Coverage,
    Rows,
    Sky,
    Cells,
    Depth16,
    Depth24,
    Material(TextureCoding, TextureKind),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Filter {
    Exact,
    Smooth,
    Repeating,
    Compared,
}

pub(crate) struct Form {
    pub internal: u32,
    pub format: u32,
    pub kind: u32,
    pub compressed: bool,
}

pub(crate) struct TextureLayout<'a> {
    pub pixels: Pixels,
    pub size: [u32; 2],
    pub layers: u32,
    pub levels: u32,
    pub filter: Filter,
    pub anisotropy: f32,
    pub data: Option<&'a [u8]>,
}

pub(crate) struct Texture {
    pub raw: glow::NativeTexture,
    pub target: u32,
    pub pixels: Pixels,
    pub size: [u32; 2],
    pub bytes: usize,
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

impl Pixels {
    pub fn form(self) -> Form {
        let plain = |internal, format, kind| Form {
            internal,
            format,
            kind,
            compressed: false,
        };
        match self {
            Self::Rgba8 => plain(glow::RGBA8, glow::RGBA, glow::UNSIGNED_BYTE),
            Self::Coverage => plain(glow::R8, glow::RED, glow::UNSIGNED_BYTE),
            Self::Rows => plain(glow::RGBA32F, glow::RGBA, glow::FLOAT),
            Self::Sky => plain(glow::R11F_G11F_B10F, glow::RGB, glow::FLOAT),
            Self::Cells => plain(glow::RGBA8UI, glow::RGBA_INTEGER, glow::UNSIGNED_BYTE),
            Self::Depth16 => plain(
                glow::DEPTH_COMPONENT16,
                glow::DEPTH_COMPONENT,
                glow::UNSIGNED_SHORT,
            ),
            Self::Depth24 => plain(glow::DEPTH_COMPONENT24, glow::DEPTH_COMPONENT, glow::UNSIGNED_INT),
            Self::Material(TextureCoding::Plain, TextureKind::Color | TextureKind::ColorCutout) => {
                plain(glow::SRGB8_ALPHA8, glow::RGBA, glow::UNSIGNED_BYTE)
            }
            Self::Material(TextureCoding::Plain, _) => plain(glow::RGBA8, glow::RGBA, glow::UNSIGNED_BYTE),
            Self::Material(coding, kind) => Form {
                internal: block(coding, kind),
                format: 0,
                kind: 0,
                compressed: true,
            },
        }
    }

    pub fn level_bytes(self, size: [u32; 2], level: u32) -> usize {
        let size = size.map(|side| (side >> level).max(1));
        let texels = size[0] as usize * size[1] as usize;
        match self {
            Self::Rgba8 | Self::Cells | Self::Depth24 => texels * 4,
            Self::Coverage => texels,
            Self::Rows => texels * 16,
            Self::Sky => texels * 12,
            Self::Depth16 => texels * 2,
            Self::Material(coding, kind) => coding.mip_bytes(kind, size),
        }
    }

    pub fn bytes_before(self, size: [u32; 2], level: u32) -> usize {
        (0..level).map(|level| self.level_bytes(size, level)).sum()
    }
}

impl<'a> TextureLayout<'a> {
    pub fn plain(pixels: Pixels, size: [u32; 2], filter: Filter, data: Option<&'a [u8]>) -> Self {
        Self {
            pixels,
            size,
            layers: 0,
            levels: 1,
            filter,
            anisotropy: 1.0,
            data,
        }
    }
}
