use crate::context::Context;
use crate::failed;
use crate::memory::{Memory, Slice};
use crate::streaming::{StreamPool, StreamSlice};
use ash::vk;
use thrust_core::Result;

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
    Shared,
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
    Depth16,
    R32Uint,
    Rgb9e5,
}

impl Format {
    pub(crate) fn raw(self) -> vk::Format {
        match self {
            Self::Rgba16Float => vk::Format::R16G16B16A16_SFLOAT,
            Self::Rg16Float => vk::Format::R16G16_SFLOAT,
            Self::R32Float => vk::Format::R32_SFLOAT,
            Self::Rgba8Unorm => vk::Format::R8G8B8A8_UNORM,
            Self::Rgba16Snorm => vk::Format::R16G16B16A16_SNORM,
            Self::Bc1Srgb => vk::Format::BC1_RGB_SRGB_BLOCK,
            Self::Bc1Unorm => vk::Format::BC1_RGB_UNORM_BLOCK,
            Self::Bc3Srgb => vk::Format::BC3_SRGB_BLOCK,
            Self::Bc4Unorm => vk::Format::BC4_UNORM_BLOCK,
            Self::Bc5Unorm => vk::Format::BC5_UNORM_BLOCK,
            Self::Depth32Float => vk::Format::D32_SFLOAT,
            Self::R32Uint => vk::Format::R32_UINT,
            Self::Rgb9e5 => vk::Format::E5B9G9R9_UFLOAT_PACK32,
            Self::Depth16 => vk::Format::D16_UNORM,
        }
    }

    pub(crate) fn compressed(self) -> bool {
        matches!(
            self,
            Self::Bc1Srgb | Self::Bc1Unorm | Self::Bc3Srgb | Self::Bc4Unorm | Self::Bc5Unorm
        )
    }

    pub(crate) fn drawn(self) -> bool {
        self.deep()
    }

    fn deep(self) -> bool {
        matches!(self, Self::Depth16 | Self::Depth32Float)
    }

    pub(crate) fn range(self, mips: u32) -> vk::ImageSubresourceRange {
        let mut range = color_range(0, mips);
        if self.deep() {
            range.aspect_mask = vk::ImageAspectFlags::DEPTH;
        }
        range
    }

    fn storage(self) -> bool {
        !self.compressed() && !self.drawn() && !matches!(self, Self::Rgb9e5)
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
            Self::Depth16 => texels * 2,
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

pub(crate) struct Buffer {
    pub raw: vk::Buffer,
    pub address: u64,
    pub size: u64,
    pub slice: Slice,
}

pub(crate) struct Image {
    pub raw: vk::Image,
    pub view: vk::ImageView,
    pub storage_view: vk::ImageView,
    pub desc: ImageDesc,
    pub streamed: Option<StreamSlice>,
    pub owned: Option<Slice>,
}

impl Buffer {
    pub fn new(context: &Context, memory: &mut Memory, size: u64, kind: BufferKind) -> Result<Self> {
        Self::place(context, memory, size, kind, false)
    }

    pub fn transient(context: &Context, memory: &mut Memory, size: u64, kind: BufferKind) -> Result<Self> {
        Self::place(context, memory, size, kind, true)
    }

    fn place(
        context: &Context,
        memory: &mut Memory,
        size: u64,
        kind: BufferKind,
        transient: bool,
    ) -> Result<Self> {
        let base = vk::BufferUsageFlags::TRANSFER_SRC
            | vk::BufferUsageFlags::TRANSFER_DST
            | vk::BufferUsageFlags::INDIRECT_BUFFER
            | vk::BufferUsageFlags::SHADER_DEVICE_ADDRESS;
        let usage = match kind {
            BufferKind::AccelStorage => base | vk::BufferUsageFlags::ACCELERATION_STRUCTURE_STORAGE_KHR,
            _ => {
                let input = if context.rays {
                    vk::BufferUsageFlags::ACCELERATION_STRUCTURE_BUILD_INPUT_READ_ONLY_KHR
                } else {
                    vk::BufferUsageFlags::empty()
                };
                let table = if context.launch.is_some() {
                    vk::BufferUsageFlags::SHADER_BINDING_TABLE_KHR
                } else {
                    vk::BufferUsageFlags::empty()
                };
                base | vk::BufferUsageFlags::STORAGE_BUFFER | input | table
            }
        };
        let coherent = vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT;
        let flags = match kind {
            BufferKind::Device | BufferKind::AccelStorage => vk::MemoryPropertyFlags::DEVICE_LOCAL,
            BufferKind::Upload | BufferKind::Shared => coherent,
            BufferKind::Readback => coherent | vk::MemoryPropertyFlags::HOST_CACHED,
        };
        let size = size.max(16);
        let info = vk::BufferCreateInfo::default().size(size).usage(usage);
        let raw = unsafe { context.device.create_buffer(&info, None) }.map_err(failed("create buffer"))?;
        let mut needs = unsafe { context.device.get_buffer_memory_requirements(raw) };
        needs.alignment = needs.alignment.max(context.scratch_alignment).max(256);
        let near = match kind {
            BufferKind::Shared => memory
                .allocate_near(context, needs, flags | vk::MemoryPropertyFlags::DEVICE_LOCAL)
                .ok(),
            _ => None,
        };
        let slice = near.map_or_else(|| memory.allocate(context, needs, flags, true, transient), Ok);
        let slice = slice.inspect_err(|_| unsafe { context.device.destroy_buffer(raw, None) })?;
        let bound = unsafe { context.device.bind_buffer_memory(raw, slice.memory, slice.offset) };
        if let Err(error) = bound {
            unsafe { context.device.destroy_buffer(raw, None) };
            memory.release(context, slice);
            return Err(failed("bind buffer")(error));
        }
        let address = unsafe {
            context
                .device
                .get_buffer_device_address(&vk::BufferDeviceAddressInfo::default().buffer(raw))
        };
        Ok(Self {
            raw,
            address,
            size,
            slice,
        })
    }

    pub fn destroy(&self, context: &Context, memory: &mut Memory) {
        unsafe { context.device.destroy_buffer(self.raw, None) };
        memory.release(context, self.slice);
    }
}

impl Image {
    pub fn new(context: &Context, memory: &mut Memory, desc: ImageDesc) -> Result<Self> {
        Self::place(context, memory, desc, false)
    }

    pub fn target(context: &Context, memory: &mut Memory, desc: ImageDesc) -> Result<Self> {
        Self::place(context, memory, desc, true)
    }

    fn place(context: &Context, memory: &mut Memory, desc: ImageDesc, transient: bool) -> Result<Self> {
        let raw = create_raw(context, desc, vk::ImageCreateFlags::empty())?;
        let needs = unsafe { context.device.get_image_memory_requirements(raw) };
        let local = vk::MemoryPropertyFlags::DEVICE_LOCAL;
        let slice = memory
            .allocate(context, needs, local, false, transient)
            .inspect_err(|_| unsafe { context.device.destroy_image(raw, None) })?;
        let mut image =
            Self::bind(context, raw, desc, slice, None).inspect_err(|_| memory.release(context, slice))?;
        image.owned = Some(slice);
        Ok(image)
    }

    pub fn streamed(
        context: &Context,
        memory: &mut Memory,
        pool: &mut StreamPool,
        desc: ImageDesc,
    ) -> Result<Option<Self>> {
        let raw = create_raw(context, desc, vk::ImageCreateFlags::empty())?;
        let needs = unsafe { context.device.get_image_memory_requirements(raw) };
        let taken = pool.take(context, memory, needs);
        let Ok(Some((streamed, slice))) = taken else {
            unsafe { context.device.destroy_image(raw, None) };
            return taken.map(|_| None);
        };
        Self::bind(context, raw, desc, slice, Some(streamed))
            .map(Some)
            .inspect_err(|_| pool.give(context, memory, streamed))
    }

    pub fn vacant(desc: ImageDesc) -> Self {
        Self {
            raw: vk::Image::null(),
            view: vk::ImageView::null(),
            storage_view: vk::ImageView::null(),
            desc,
            streamed: None,
            owned: None,
        }
    }

    pub fn whole(&self) -> vk::ImageSubresourceRange {
        vk::ImageSubresourceRange {
            aspect_mask: self.desc.format.range(1).aspect_mask,
            ..color_range(0, self.desc.mips)
        }
    }

    pub fn bind(
        context: &Context,
        raw: vk::Image,
        desc: ImageDesc,
        slice: Slice,
        streamed: Option<StreamSlice>,
    ) -> Result<Self> {
        unsafe { context.device.bind_image_memory(raw, slice.memory, slice.offset) }
            .map_err(failed("bind image"))
            .inspect_err(|_| unsafe { context.device.destroy_image(raw, None) })?;
        let mut image = Self::view_of(context, raw, desc, None)?;
        image.streamed = streamed;
        Ok(image)
    }

    pub fn view_of(context: &Context, raw: vk::Image, desc: ImageDesc, owned: Option<Slice>) -> Result<Self> {
        let mut image = Self {
            raw,
            owned,
            ..Self::vacant(desc)
        };
        match image.add_views(context) {
            Ok(()) => Ok(image),
            Err(error) => {
                image.destroy(context);
                Err(error)
            }
        }
    }

    fn add_views(&mut self, context: &Context) -> Result<()> {
        let (raw, format) = (self.raw, self.desc.format);
        self.view = create_view(context, raw, format, self.desc.mips)?;
        if format.storage() {
            self.storage_view = create_view(context, raw, format, 1)?;
        }
        Ok(())
    }

    pub fn destroy(&self, context: &Context) {
        unsafe {
            context.device.destroy_image_view(self.view, None);
            context.device.destroy_image_view(self.storage_view, None);
            context.device.destroy_image(self.raw, None);
        }
    }
}

pub(crate) fn create_raw(
    context: &Context,
    desc: ImageDesc,
    flags: vk::ImageCreateFlags,
) -> Result<vk::Image> {
    let mut usage = vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST;
    if desc.format.storage() {
        usage |= vk::ImageUsageFlags::STORAGE | vk::ImageUsageFlags::TRANSFER_SRC;
    }
    match desc.format {
        Format::Depth32Float | Format::Depth16 => usage |= vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT,
        Format::R32Uint | Format::Rgba8Unorm | Format::Rgba16Float | Format::Rg16Float => {
            usage |= vk::ImageUsageFlags::COLOR_ATTACHMENT
        }
        _ => {}
    }
    let info = vk::ImageCreateInfo::default()
        .flags(flags)
        .image_type(vk::ImageType::TYPE_2D)
        .format(desc.format.raw())
        .extent(vk::Extent3D {
            width: desc.width,
            height: desc.height,
            depth: 1,
        })
        .mip_levels(desc.mips)
        .array_layers(1)
        .samples(vk::SampleCountFlags::TYPE_1)
        .usage(usage);
    unsafe { context.device.create_image(&info, None) }.map_err(failed("create image"))
}

fn create_view(context: &Context, image: vk::Image, format: Format, mips: u32) -> Result<vk::ImageView> {
    let info = vk::ImageViewCreateInfo::default()
        .image(image)
        .view_type(vk::ImageViewType::TYPE_2D)
        .format(format.raw())
        .subresource_range(format.range(mips));
    unsafe { context.device.create_image_view(&info, None) }.map_err(failed("create view"))
}

pub(crate) fn color_range(base: u32, count: u32) -> vk::ImageSubresourceRange {
    vk::ImageSubresourceRange {
        aspect_mask: vk::ImageAspectFlags::COLOR,
        base_mip_level: base,
        level_count: count,
        base_array_layer: 0,
        layer_count: 1,
    }
}

pub(crate) fn color_layer(mip: u32) -> vk::ImageSubresourceLayers {
    vk::ImageSubresourceLayers {
        aspect_mask: vk::ImageAspectFlags::COLOR,
        mip_level: mip,
        base_array_layer: 0,
        layer_count: 1,
    }
}
