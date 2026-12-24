use crate::metal::{RawBuffer, RawDevice, RawHeap, RawTexture, missing};
use crate::types::{Format, ImageDesc};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_metal::{
    MTLBlitCommandEncoder, MTLDevice, MTLHazardTrackingMode, MTLOrigin, MTLPixelFormat, MTLSize,
    MTLStorageMode, MTLTextureDescriptor, MTLTextureUsage,
};
use thrust_core::Result;

impl Format {
    pub(crate) fn raw(self) -> MTLPixelFormat {
        match self {
            Self::Rgba16Float => MTLPixelFormat::RGBA16Float,
            Self::Rg16Float => MTLPixelFormat::RG16Float,
            Self::R32Float => MTLPixelFormat::R32Float,
            Self::Rgba8Unorm => MTLPixelFormat::RGBA8Unorm,
            Self::Rgba16Snorm => MTLPixelFormat::RGBA16Snorm,
            Self::Bc1Srgb => MTLPixelFormat::BC1_RGBA_sRGB,
            Self::Bc1Unorm => MTLPixelFormat::BC1_RGBA,
            Self::Bc3Srgb => MTLPixelFormat::BC3_RGBA_sRGB,
            Self::Bc4Unorm => MTLPixelFormat::BC4_RUnorm,
            Self::Bc5Unorm => MTLPixelFormat::BC5_RGUnorm,
            Self::Depth32Float => MTLPixelFormat::Depth32Float,
            Self::R32Uint => MTLPixelFormat::R32Uint,
            Self::Rgb9e5 => MTLPixelFormat::RGB9E5Float,
        }
    }

    pub(crate) fn row_bytes(self, width: u32) -> usize {
        self.mip_bytes(width, 1)
    }
}

pub(crate) struct Buffer {
    pub raw: RawBuffer,
    pub address: u64,
    pub size: u64,
    pub mapped: *mut u8,
    pub storage: Option<RawHeap>,
}

pub(crate) struct Image {
    pub raw: Option<RawTexture>,
    pub desc: ImageDesc,
    pub placed: bool,
    pub streamed: u64,
}

impl Image {
    pub fn vacant(desc: ImageDesc) -> Self {
        Self {
            raw: None,
            desc,
            placed: false,
            streamed: 0,
        }
    }

    pub fn new(device: &RawDevice, desc: ImageDesc) -> Result<Self> {
        let raw = device
            .newTextureWithDescriptor(&describe(desc))
            .ok_or_else(missing("an image"))?;
        Ok(Self {
            raw: Some(raw),
            ..Self::vacant(desc)
        })
    }

    pub fn raw(&self) -> Result<&RawTexture> {
        self.raw.as_ref().ok_or_else(missing("a vacant image"))
    }
}

pub(crate) fn describe(desc: ImageDesc) -> Retained<MTLTextureDescriptor> {
    let info = MTLTextureDescriptor::new();
    let mut usage = MTLTextureUsage::ShaderRead;
    if desc.format.storage() {
        usage |= MTLTextureUsage::ShaderWrite;
    }
    if matches!(
        desc.format,
        Format::Depth32Float | Format::R32Uint | Format::Rgba16Float | Format::Rgba8Unorm
    ) {
        usage |= MTLTextureUsage::RenderTarget;
    }
    info.setPixelFormat(desc.format.raw());
    unsafe {
        info.setWidth(desc.width as usize);
        info.setHeight(desc.height as usize);
        info.setMipmapLevelCount(desc.mips as usize);
    }
    info.setStorageMode(MTLStorageMode::Private);
    info.setHazardTrackingMode(MTLHazardTrackingMode::Untracked);
    info.setUsage(usage);
    info
}

pub(crate) const ORIGIN: MTLOrigin = MTLOrigin { x: 0, y: 0, z: 0 };

pub(crate) fn extent(width: u32, height: u32) -> MTLSize {
    MTLSize {
        width: width as usize,
        height: height as usize,
        depth: 1,
    }
}

pub(crate) fn copy_mips(
    encoder: &ProtocolObject<dyn MTLBlitCommandEncoder>,
    image: &Image,
    source: &RawBuffer,
    mut offset: u64,
) -> Result<()> {
    let (raw, desc) = (image.raw()?, image.desc);
    for mip in 0..desc.mips {
        let (width, height) = ((desc.width >> mip).max(1), (desc.height >> mip).max(1));
        let bytes = desc.format.mip_bytes(width, height);
        unsafe {
            encoder.copyFromBuffer_sourceOffset_sourceBytesPerRow_sourceBytesPerImage_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                source, offset as usize, desc.format.row_bytes(width), bytes, extent(width, height), raw, 0, mip as usize, ORIGIN,
            );
        }
        offset += bytes as u64;
    }
    Ok(())
}
