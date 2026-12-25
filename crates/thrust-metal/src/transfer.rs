#![allow(unsafe_code)]

use crate::backend::{Metal, Texture};
use crate::formats::{pack_color, row_bytes, stored_bytes};
use crate::recorder::{fill, memory};
use objc2_metal::{MTLBlitCommandEncoder, MTLBuffer, MTLDevice, MTLOrigin, MTLResourceOptions, MTLSize};
use std::ptr::NonNull;
use thrust_core::{Result, bytemuck};
use thrust_raster::backend::{Backend, Pixels};

pub(crate) fn size(width: usize, height: usize) -> MTLSize {
    MTLSize {
        width,
        height,
        depth: 1,
    }
}

pub(crate) fn origin(x: usize, y: usize) -> MTLOrigin {
    MTLOrigin { x, y, z: 0 }
}

impl Metal {
    pub(crate) fn upload(
        &self,
        texture: &Texture,
        layer: usize,
        level: u32,
        place: [usize; 4],
        bytes: &[u8],
    ) -> Result<()> {
        let [x, y, width, height] = place;
        let stored = stored_bytes(texture.pixels, bytes.len());
        let mut recorder = self.recorder.borrow_mut();
        let (staging, offset) = recorder.stage(stored)?;
        if texture.pixels == Pixels::Sky {
            let start = unsafe { staging.contents().cast::<u8>().add(offset).cast::<u32>() };
            for (index, color) in bytemuck::cast_slice::<u8, [f32; 3]>(bytes).iter().enumerate() {
                unsafe { start.add(index).write(pack_color(*color)) };
            }
        } else {
            fill(&staging, offset, bytes)?;
        }
        let row = row_bytes(texture.pixels, width as u32);
        unsafe {
            recorder
                .copies()?
                .copyFromBuffer_sourceOffset_sourceBytesPerRow_sourceBytesPerImage_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                    &staging,
                    offset,
                    row,
                    stored,
                    size(width, height),
                    &texture.raw,
                    layer,
                    level as usize,
                    origin(x, y),
                );
        }
        Ok(())
    }

    pub(crate) fn copy_out(&self) -> Result<Vec<u8>> {
        let [width, height] = self.targets.output.map(|side| side as usize);
        let bytes = width * height * 4;
        let buffer = self
            .gpu
            .newBufferWithLength_options(bytes, MTLResourceOptions::StorageModeShared)
            .ok_or_else(|| memory("a picture"))?;
        unsafe {
            self.recorder
                .borrow_mut()
                .copies()?
                .copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toBuffer_destinationOffset_destinationBytesPerRow_destinationBytesPerImage(
                    self.targets.finished(),
                    0,
                    0,
                    origin(0, 0),
                    size(width, height),
                    &buffer,
                    0,
                    width * 4,
                    bytes,
                );
        }
        self.check("read picture")?;
        let start: NonNull<u8> = buffer.contents().cast();
        let mut pixels = unsafe { std::slice::from_raw_parts(start.as_ptr(), bytes) }.to_vec();
        for alpha in pixels.iter_mut().skip(3).step_by(4) {
            *alpha = 255;
        }
        Ok(pixels)
    }
}
