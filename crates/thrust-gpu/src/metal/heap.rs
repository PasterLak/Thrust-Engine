use crate::metal::device::Gpu;
use crate::metal::images::{Image, describe};
use crate::metal::missing;
use crate::types::{HeapId, ImageDesc, ImageId, ImageNeeds, ImagePlace};
use objc2_metal::{MTLDevice, MTLHeap};
use thrust_core::Result;

impl Gpu {
    pub fn image_needs(&self, desc: ImageDesc) -> Result<ImageNeeds> {
        let needs = self.device.heapTextureSizeAndAlignWithDescriptor(&describe(desc));
        Ok(ImageNeeds {
            bytes: needs.size as u64,
            alignment: needs.align as u64,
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
            self.vacate(*id, *desc);
        }
        if let Some(old) = heap.and_then(|heap| self.heaps[heap.0 as usize].take()) {
            self.residency.remove_heap(&old);
        }
        let heap = heap.unwrap_or(HeapId(self.heaps.len() as u32));
        if heap.0 as usize == self.heaps.len() {
            self.heaps.push(None);
        }
        let mut align = 1;
        for (_, desc, _) in places {
            align = align.max(self.image_needs(*desc)?.alignment);
        }
        let raw = self.allocate_heap(bytes.max(1).next_multiple_of(align))?;
        for (id, desc, offset) in places {
            let Some(offset) = offset else { continue };
            let texture = unsafe { raw.newTextureWithDescriptor_offset(&describe(*desc), *offset as usize) };
            let image = Image {
                raw: Some(texture.ok_or_else(missing("a placed image"))?),
                placed: true,
                ..Image::vacant(*desc)
            };
            self.add_image(image, Some(*id))?;
        }
        self.heaps[heap.0 as usize] = Some(raw);
        Ok(heap)
    }
}
