#![allow(unsafe_code)]

use crate::backend::{Buffer, Metal};
use crate::extras::LensData;
use crate::pass::{Slot, screen, vertex_bytes};
use crate::recorder::RawBuffer;
use objc2_metal::{MTLIndexType, MTLPrimitiveType, MTLRenderCommandEncoder};
use thrust_core::math::Mat4;
use thrust_raster::backend::reversed;

const NEAR_LAYER: i32 = -1;
const FAR_LAYER: i32 = 0;

#[derive(Default)]
pub(crate) struct Laying {
    pub scene_lens: Mat4,
    indices: Option<RawBuffer>,
}

impl Metal {
    pub(crate) fn start_ground(&mut self, indices: &Buffer, lens: Mat4) {
        self.laying.indices = Some(indices.raw.clone());
        let Some(encoder) = &self.open else { return };
        encoder.setRenderPipelineState(&self.pipelines.soil);
        let (matrix, layer) = if lens == self.laying.scene_lens {
            (lens, NEAR_LAYER)
        } else {
            (reversed(lens), FAR_LAYER)
        };
        vertex_bytes(encoder, Slot::Lens, &LensData::new(matrix, layer));
    }

    pub(crate) fn start_ground_cast(&mut self, indices: &Buffer, lens: Mat4) {
        self.laying.indices = Some(indices.raw.clone());
        let Some(encoder) = &self.open else { return };
        encoder.setRenderPipelineState(&self.pipelines.soil_cast);
        vertex_bytes(encoder, Slot::Lens, &LensData::new(lens, NEAR_LAYER));
    }

    pub(crate) fn put_patch(&self, vertices: &Buffer, start: usize, rows: [[f32; 4]; 3], count: u32) {
        let encoder = self.open.as_ref().filter(|_| !self.hidden);
        let (Some(encoder), Some(indices)) = (encoder, &self.laying.indices) else {
            return;
        };
        vertex_bytes(encoder, Slot::Paint, &[rows[0], rows[1], rows[2], [0.0; 4]]);
        unsafe {
            encoder.setVertexBuffer_offset_atIndex(Some(&vertices.raw), start, Slot::Patch as usize);
            encoder.drawIndexedPrimitives_indexCount_indexType_indexBuffer_indexBufferOffset(
                MTLPrimitiveType::Triangle,
                count as usize,
                MTLIndexType::UInt16,
                indices,
                0,
            );
        }
    }

    pub(crate) fn empty_depth(&self) {
        if let Some(encoder) = self.open.as_ref().filter(|_| !self.hidden) {
            encoder.setDepthStencilState(Some(&self.shaders.empty_depth));
            screen(encoder, &self.pipelines.empty);
        }
    }
}
