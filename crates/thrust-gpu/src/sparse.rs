use crate::Commands;
use crate::context::Context;
use crate::device::Gpu;
use crate::failed;
use crate::resources::{
    Buffer, BufferId, BufferKind, Format, Image, ImageDesc, ImageId, color_layer, create_raw,
};
use crate::upload::prepare_images;
use ash::vk;
use thrust_core::{Error, Result};

pub const PAGE_BYTES: u64 = 64 << 10;
const MOST_BINDS: usize = 128;
const MOST_COPIES: usize = 64;

#[derive(Clone, Copy)]
pub struct PageMemory {
    memory: vk::DeviceMemory,
    offset: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct PageBind {
    pub image: ImageId,
    pub mip: u32,
    pub cell: [u32; 2],
    pub page: Option<u32>,
}

#[derive(Clone, Copy, Debug)]
pub struct PageCopy {
    pub image: ImageId,
    pub mip: u32,
    pub cell: [u32; 2],
    pub offset: u64,
}

pub struct PagedImage<'a> {
    pub desc: ImageDesc,
    pub kept: u32,
    pub data: &'a [u8],
}

struct Plan {
    raw: vk::Image,
    desc: ImageDesc,
    cell: [u32; 2],
    tail_mip: u32,
    tail_offset: u64,
    tail_bytes: u64,
}

fn grid(desc: ImageDesc, cell: [u32; 2], mip: u32) -> [u32; 2] {
    [(desc.width >> mip) / cell[0], (desc.height >> mip) / cell[1]]
}

fn region(cell: [u32; 2], [x, y]: [u32; 2]) -> (vk::Offset3D, vk::Extent3D) {
    let offset = vk::Offset3D {
        x: (x * cell[0]) as i32,
        y: (y * cell[1]) as i32,
        z: 0,
    };
    let extent = vk::Extent3D {
        width: cell[0],
        height: cell[1],
        depth: 1,
    };
    (offset, extent)
}

fn plan(context: &Context, image: &PagedImage<'_>, cell: [u32; 2]) -> Result<(Plan, vk::MemoryRequirements)> {
    let flags = vk::ImageCreateFlags::SPARSE_BINDING | vk::ImageCreateFlags::SPARSE_RESIDENCY;
    let raw = create_raw(context, image.desc, flags)?;
    let device = &context.device;
    let needs = unsafe { device.get_image_memory_requirements(raw) };
    let parts = unsafe { device.get_image_sparse_memory_requirements(raw) };
    let fits = parts.first().filter(|part| {
        parts.len() == 1 && needs.alignment <= PAGE_BYTES && part.image_mip_tail_first_lod >= image.kept
    });
    let Some(part) = fits else {
        unsafe { device.destroy_image(raw, None) };
        return Err(Error::new(
            "gpu.pages",
            "the driver lays pages out in an unknown way",
        ));
    };
    let plan = Plan {
        raw,
        desc: image.desc,
        cell,
        tail_mip: part.image_mip_tail_first_lod.min(image.desc.mips),
        tail_offset: part.image_mip_tail_offset,
        tail_bytes: part.image_mip_tail_size.next_multiple_of(PAGE_BYTES),
    };
    Ok((plan, needs))
}

impl Plan {
    fn pinned(&self, kept: u32) -> u64 {
        let cells = |mip| {
            grid(self.desc, self.cell, mip)
                .iter()
                .map(|side| u64::from(*side))
                .product::<u64>()
        };
        (kept..self.tail_mip).map(cells).sum::<u64>() * PAGE_BYTES + self.tail_bytes
    }
}

impl Gpu {
    pub fn page_cell(&self, format: Format) -> Option<[u32; 2]> {
        if !self.context.pages {
            return None;
        }
        let usage = vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST;
        let found = unsafe {
            self.context
                .instance
                .get_physical_device_sparse_image_format_properties(
                    self.context.physical,
                    format.raw(),
                    vk::ImageType::TYPE_2D,
                    vk::SampleCountFlags::TYPE_1,
                    usage,
                    vk::ImageTiling::OPTIMAL,
                )
        };
        let size = found.first()?.image_granularity;
        let bytes = format.mip_bytes(size.width, size.height) as u64;
        let cell = [size.width, size.height];
        (bytes == PAGE_BYTES && self.cell_of(format).ok() == Some(cell)).then_some(cell)
    }

    pub fn create_paged_images(
        &mut self,
        images: &[PagedImage<'_>],
        pages: u32,
    ) -> Result<(Vec<ImageId>, PageMemory)> {
        let mut plans = Vec::with_capacity(images.len());
        let mut types = u32::MAX;
        for image in images {
            let cell = self.page_cell(image.desc.format);
            let cell = cell.ok_or_else(|| Error::new("gpu.pages", "this format has no pages"))?;
            let (plan, needs) = plan(&self.context, image, cell)?;
            types &= needs.memory_type_bits;
            plans.push(plan);
        }
        let pinned: u64 = plans
            .iter()
            .zip(images)
            .map(|(plan, image)| plan.pinned(image.kept))
            .sum();
        let needs = vk::MemoryRequirements {
            size: pinned + u64::from(pages) * PAGE_BYTES,
            alignment: PAGE_BYTES,
            memory_type_bits: types,
        };
        let local = vk::MemoryPropertyFlags::DEVICE_LOCAL;
        let slice = self.memory.allocate(&self.context, needs, local, false, false)?;
        let mut offset = slice.offset;
        let mut ids = Vec::with_capacity(plans.len());
        for (index, (plan, image)) in plans.iter().zip(images).enumerate() {
            self.pin(plan, image.kept, slice.memory, &mut offset)?;
            let made = Image::view_of(&self.context, plan.raw, plan.desc, (index == 0).then_some(slice))?;
            self.fill_kept(&made, image)?;
            ids.push(self.add_scoped_image(made)?);
        }
        let memory = slice.memory;
        Ok((ids, PageMemory { memory, offset }))
    }

    fn pin(&self, plan: &Plan, kept: u32, memory: vk::DeviceMemory, offset: &mut u64) -> Result<()> {
        let mut binds = Vec::new();
        for mip in kept..plan.tail_mip {
            let [wide, high] = grid(plan.desc, plan.cell, mip);
            for index in 0..wide * high {
                let (place, extent) = region(plan.cell, [index % wide, index / wide]);
                binds.push(
                    vk::SparseImageMemoryBind::default()
                        .subresource(vk::ImageSubresource {
                            aspect_mask: vk::ImageAspectFlags::COLOR,
                            mip_level: mip,
                            array_layer: 0,
                        })
                        .offset(place)
                        .extent(extent)
                        .memory(memory)
                        .memory_offset(*offset),
                );
                *offset += PAGE_BYTES;
            }
        }
        let tail = [vk::SparseMemoryBind::default()
            .resource_offset(plan.tail_offset)
            .size(plan.tail_bytes)
            .memory(memory)
            .memory_offset(*offset)];
        *offset += plan.tail_bytes;
        let own = [vk::SparseImageMemoryBindInfo::default()
            .image(plan.raw)
            .binds(&binds)];
        let opaque = [vk::SparseImageOpaqueMemoryBindInfo::default()
            .image(plan.raw)
            .binds(&tail)];
        let mut info = vk::BindSparseInfo::default();
        if !binds.is_empty() {
            info = info.image_binds(&own);
        }
        if plan.tail_bytes > 0 {
            info = info.image_opaque_binds(&opaque);
        }
        let (device, queue) = (&self.context.device, self.context.queue);
        unsafe {
            device
                .queue_bind_sparse(queue, &[info], vk::Fence::null())
                .map_err(failed("bind pages"))?;
            device.queue_wait_idle(queue).map_err(failed("wait for pages"))
        }
    }

    fn fill_kept(&mut self, image: &Image, source: &PagedImage<'_>) -> Result<()> {
        let size = source.data.len() as u64;
        let staging = Buffer::transient(&self.context, &mut self.memory, size, BufferKind::Upload)?;
        unsafe {
            std::ptr::copy_nonoverlapping(source.data.as_ptr(), staging.slice.mapped, source.data.len())
        };
        let copied = self.submit_once(|device, commands| {
            prepare_images(device, commands, image);
            let mut offset = 0;
            for mip in source.kept..image.desc.mips {
                let [width, height] = [image.desc.width, image.desc.height].map(|side| (side >> mip).max(1));
                let copy = [vk::BufferImageCopy::default()
                    .buffer_offset(offset)
                    .image_subresource(color_layer(mip))
                    .image_extent(vk::Extent3D {
                        width,
                        height,
                        depth: 1,
                    })];
                let general = vk::ImageLayout::GENERAL;
                unsafe { device.cmd_copy_buffer_to_image(commands, staging.raw, image.raw, general, &copy) };
                offset += image.desc.format.mip_bytes(width, height) as u64;
            }
        });
        staging.destroy(&self.context, &mut self.memory);
        copied
    }

    pub(crate) fn take_bound(&mut self) -> Option<vk::Semaphore> {
        std::mem::take(&mut self.pages_bound).then(|| self.frames[self.frame].bound)
    }

    pub fn bind_pages(&mut self, pool: PageMemory, binds: &[PageBind]) -> Result<()> {
        if binds.is_empty() {
            return Ok(());
        }
        if binds.len() > MOST_BINDS {
            return Err(Error::new("gpu.pages", "too many pages at once"));
        }
        let mut places = [vk::SparseImageMemoryBind::default(); MOST_BINDS];
        for (place, bind) in places.iter_mut().zip(binds) {
            let desc = self.images[bind.image.0 as usize].desc;
            let (offset, extent) = region(self.cell_of(desc.format)?, bind.cell);
            *place = vk::SparseImageMemoryBind::default()
                .subresource(vk::ImageSubresource {
                    aspect_mask: vk::ImageAspectFlags::COLOR,
                    mip_level: bind.mip,
                    array_layer: 0,
                })
                .offset(offset)
                .extent(extent);
            if let Some(page) = bind.page {
                *place = place
                    .memory(pool.memory)
                    .memory_offset(pool.offset + u64::from(page) * PAGE_BYTES);
            }
        }
        let mut infos = [vk::SparseImageMemoryBindInfo::default(); MOST_BINDS];
        for ((info, place), bind) in infos.iter_mut().zip(places.chunks(1)).zip(binds) {
            *info = info.image(self.images[bind.image.0 as usize].raw).binds(place);
        }
        let bound = [self.frames[self.frame].bound];
        let mut info = vk::BindSparseInfo::default()
            .image_binds(&infos[..binds.len()])
            .signal_semaphores(&bound);
        if self.pages_bound {
            info = info.wait_semaphores(&bound);
        }
        let device = &self.context.device;
        unsafe { device.queue_bind_sparse(self.context.queue, &[info], vk::Fence::null()) }
            .map_err(failed("bind pages"))?;
        self.pages_bound = true;
        Ok(())
    }

    fn cell_of(&self, format: Format) -> Result<[u32; 2]> {
        match format.mip_bytes(4, 4) {
            8 => Ok([512, 256]),
            16 => Ok([256, 256]),
            _ => Err(Error::new("gpu.pages", "this format has no pages")),
        }
    }
}

impl Commands<'_> {
    pub fn fill_pages(&mut self, source: BufferId, copies: &[PageCopy]) -> Result<()> {
        if copies.is_empty() {
            return Ok(());
        }
        if copies.len() > MOST_COPIES {
            return Err(Error::new("gpu.pages", "too many pages at once"));
        }
        let source = self.gpu.buffer(source)?.raw;
        self.full_barrier();
        let mut regions = [vk::BufferImageCopy::default(); MOST_COPIES];
        for (region_of, copy) in regions.iter_mut().zip(copies) {
            let desc = self.gpu.images[copy.image.0 as usize].desc;
            let (offset, extent) = region(self.gpu.cell_of(desc.format)?, copy.cell);
            *region_of = vk::BufferImageCopy::default()
                .buffer_offset(copy.offset)
                .image_subresource(color_layer(copy.mip))
                .image_offset(offset)
                .image_extent(extent);
        }
        let raw = self.raw;
        let images = &self.gpu.images;
        self.timed("pages", |device, _| {
            for (region, copy) in regions.chunks(1).zip(copies) {
                let target = images[copy.image.0 as usize].raw;
                let general = vk::ImageLayout::GENERAL;
                unsafe { device.cmd_copy_buffer_to_image(raw, source, target, general, region) };
            }
        });
        self.full_barrier();
        Ok(())
    }

    pub fn fill_words(&mut self, target: BufferId, word: u32) -> Result<()> {
        let target = self.gpu.buffer(target)?.raw;
        self.full_barrier();
        let device = &self.gpu.context.device;
        unsafe { device.cmd_fill_buffer(self.raw, target, 0, vk::WHOLE_SIZE, word) };
        self.full_barrier();
        Ok(())
    }
}
