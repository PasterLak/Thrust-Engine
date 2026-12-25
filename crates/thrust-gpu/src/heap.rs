use crate::context::Context;
use crate::device::Gpu;
use crate::failed;
use crate::resources::{Image, ImageDesc, ImageId, create_raw};
use ash::vk;
use thrust_core::Result;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct HeapId(u32);

#[derive(Clone, Copy, Debug)]
pub struct ImageNeeds {
    pub bytes: u64,
    pub alignment: u64,
}

pub type ImagePlace = (ImageId, ImageDesc, Option<u64>);

fn needs(context: &Context, desc: ImageDesc) -> Result<vk::MemoryRequirements> {
    let raw = create_raw(context, desc, vk::ImageCreateFlags::empty())?;
    let needs = unsafe { context.device.get_image_memory_requirements(raw) };
    unsafe { context.device.destroy_image(raw, None) };
    Ok(needs)
}

impl Gpu {
    pub fn image_needs(&self, desc: ImageDesc) -> Result<ImageNeeds> {
        let needs = needs(&self.context, desc)?;
        Ok(ImageNeeds {
            bytes: needs.size,
            alignment: needs.alignment,
        })
    }

    pub fn create_vacant_image(&mut self, desc: ImageDesc) -> Result<ImageId> {
        self.add_image(Image::vacant(desc), None)
    }

    pub fn place_images(
        &mut self,
        heap: Option<HeapId>,
        bytes: u64,
        places: &[ImagePlace],
    ) -> Result<HeapId> {
        self.wait_idle()?;
        for (id, desc, _) in places {
            let old = std::mem::replace(&mut self.images[id.0 as usize], Image::vacant(*desc));
            old.destroy(&self.context);
        }
        if let Some(slice) = heap.and_then(|heap| self.heaps[heap.0 as usize].take()) {
            self.memory.release(&self.context, slice);
        }
        let mut whole = vk::MemoryRequirements {
            size: bytes.max(1),
            alignment: 1,
            memory_type_bits: u32::MAX,
        };
        let used = || {
            places
                .iter()
                .filter_map(|(id, desc, offset)| Some((*id, *desc, (*offset)?)))
        };
        for (_, desc, _) in used() {
            let needs = needs(&self.context, desc)?;
            whole.memory_type_bits &= needs.memory_type_bits;
            whole.alignment = whole.alignment.max(needs.alignment);
        }
        let flags = vk::MemoryPropertyFlags::DEVICE_LOCAL;
        let slice = self.memory.allocate(&self.context, whole, flags, false, true)?;
        let heap = heap.unwrap_or(HeapId(self.heaps.len() as u32));
        if heap.0 as usize == self.heaps.len() {
            self.heaps.push(None);
        }
        self.heaps[heap.0 as usize] = Some(slice);
        for (id, desc, offset) in used() {
            let raw = create_raw(&self.context, desc, vk::ImageCreateFlags::empty())?;
            let mut place = slice;
            place.offset += offset;
            let image = Image::bind(&self.context, raw, desc, place, None)?;
            self.add_image(image, Some(id))?;
        }
        unsafe { self.context.device.queue_wait_idle(self.context.queue) }.map_err(failed("place images"))?;
        Ok(heap)
    }
}
