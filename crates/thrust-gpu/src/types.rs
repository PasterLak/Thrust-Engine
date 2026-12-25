pub(crate) const MAX_IMAGES: u32 = 2048;
pub(crate) const PUSH_BYTES: u32 = 72;
pub(crate) const MAX_PASSES: u32 = 64;
pub(crate) const FRAMES: usize = 2;
pub(crate) const ANISOTROPIES: [f32; 4] = [2.0, 4.0, 8.0, 16.0];
pub(crate) const SAMPLERS: usize = 2 + ANISOTROPIES.len();

pub(crate) struct ShapeNeeds {
    pub storage: u64,
    pub alignment: u64,
    pub scratch: u64,
}

pub struct GpuConfig {
    pub validation: bool,
}

#[derive(Clone, Debug)]
pub struct GpuCaps {
    pub name: String,
    pub mesh_shaders: bool,
    pub mesh_clusters: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PipelineId(pub(crate) u32);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct BufferId(pub(crate) u32);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ImageId(pub(crate) u32);

impl ImageId {
    pub fn slot(self) -> u32 {
        self.0
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BufferKind {
    Device,
    Upload,
    Readback,
    AccelStorage,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Rgba16Float,
    Rg16Float,
    R32Float,
    Rgba8Unorm,
    Rgba16Snorm,
    Bc1Srgb,
    Bc1Unorm,
    Bc3Srgb,
    Bc4Unorm,
    Bc5Unorm,
    Depth32Float,
    R32Uint,
    Rgb9e5,
}

impl Format {
    pub(crate) fn compressed(self) -> bool {
        matches!(
            self,
            Self::Bc1Srgb | Self::Bc1Unorm | Self::Bc3Srgb | Self::Bc4Unorm | Self::Bc5Unorm
        )
    }

    pub(crate) fn storage(self) -> bool {
        !self.compressed() && !matches!(self, Self::Depth32Float | Self::Rgb9e5)
    }

    pub fn mip_bytes(self, width: u32, height: u32) -> usize {
        let blocks = width.div_ceil(4) as usize * height.div_ceil(4) as usize;
        let texels = width as usize * height as usize;
        match self {
            Self::Bc1Srgb | Self::Bc1Unorm | Self::Bc4Unorm => blocks * 8,
            Self::Bc3Srgb | Self::Bc5Unorm => blocks * 16,
            Self::Rgba16Float | Self::Rgba16Snorm => texels * 8,
            Self::Rg16Float
            | Self::R32Float
            | Self::Rgba8Unorm
            | Self::Depth32Float
            | Self::R32Uint
            | Self::Rgb9e5 => texels * 4,
        }
    }
}

#[derive(Clone, Copy)]
pub struct ImageDesc {
    pub width: u32,
    pub height: u32,
    pub mips: u32,
    pub format: Format,
}

impl ImageDesc {
    pub fn bytes(&self) -> usize {
        (0..self.mips)
            .map(|mip| {
                self.format
                    .mip_bytes((self.width >> mip).max(1), (self.height >> mip).max(1))
            })
            .sum()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Resource {
    Image(ImageId),
    Buffer(BufferId),
    Vertices,
    Shapes,
    Scene,
}

#[derive(Clone, Copy)]
pub enum Groups {
    Count([u32; 2]),
    Indirect(BufferId, u64),
}

pub struct Dispatch<'a> {
    pub name: &'static str,
    pub pipeline: PipelineId,
    pub push: &'a [u8],
    pub groups: Groups,
}

#[derive(Clone, Copy, Debug)]
pub struct PassTiming {
    pub name: &'static str,
    pub milliseconds: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct BlasId(pub(crate) u32);

#[derive(Clone, Copy)]
pub struct BlasGeometry {
    pub vertices: BufferId,
    pub vertex_offset: u64,
    pub vertex_stride: u64,
    pub vertex_count: u32,
    pub indices: BufferId,
    pub index_offset: u64,
    pub index_count: u32,
    pub opaque: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct HeapId(pub(crate) u32);

#[derive(Clone, Copy, Debug)]
pub struct ImageNeeds {
    pub bytes: u64,
    pub alignment: u64,
}

pub type ImagePlace = (ImageId, ImageDesc, Option<u64>);

pub struct ImageUpload {
    pub image: ImageId,
    pub offset: u64,
}

pub struct MeshPipeline<'a> {
    pub mesh: &'a [u32],
    pub fragment: &'a [u32],
    pub color: Format,
    pub keeps_alpha: bool,
    pub depth: Option<Format>,
    pub constants: &'a [u32],
}

#[derive(Clone, Copy)]
pub struct MeshDraw {
    pub pipeline: PipelineId,
    pub arguments_offset: u64,
}

pub struct Overlay<'a> {
    pub name: &'static str,
    pub color: ImageId,
    pub size: [u32; 2],
    pub push: &'a [u8],
    pub pipeline: PipelineId,
    pub groups: [u32; 2],
}

pub struct Raster<'a> {
    pub name: &'static str,
    pub color: ImageId,
    pub depth: ImageId,
    pub size: [u32; 2],
    pub clear: bool,
    pub push: &'a [u8],
    pub arguments: BufferId,
    pub draws: &'a [MeshDraw],
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Usage {
    Compute,
    Shade,
    Target,
    Build,
    Transfer,
    Indirect,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct UsageSet(u8);

impl Usage {
    pub const ALL: [Self; 6] = [
        Self::Compute,
        Self::Shade,
        Self::Target,
        Self::Build,
        Self::Transfer,
        Self::Indirect,
    ];
}

impl UsageSet {
    pub const NONE: Self = Self(0);

    pub fn of(usage: Usage) -> Self {
        Self(1 << usage as u8)
    }

    #[must_use]
    pub fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub fn holds(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn iter(self) -> impl Iterator<Item = Usage> {
        Usage::ALL
            .into_iter()
            .filter(move |usage| self.holds(Self::of(*usage)))
    }
}
