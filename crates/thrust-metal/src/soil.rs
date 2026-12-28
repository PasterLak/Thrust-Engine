#![allow(unsafe_code)]

use crate::backend::{Buffer, Metal};
use crate::extras::LensData;
use crate::pass::{Slot, screen, vertex_bytes};
use crate::recorder::RawBuffer;
use objc2_metal::{MTLIndexType, MTLPrimitiveType, MTLRenderCommandEncoder};
use thrust_core::math::Mat4;

const NEAR_LAYER: i32 = -1;
const FAR_LAYER: i32 = 0;

fn reversed(lens: Mat4) -> Mat4 {
    let mut rows = lens.transpose();
    rows.z_axis = (rows.w_axis - rows.z_axis) * 0.5;
    rows.transpose()
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use thrust_core::math::{Vec3, vec4};

    fn lens(near: f32, far: f32) -> Mat4 {
        let span = near - far;
        Mat4::from_cols(
            vec4(1.0, 0.0, 0.0, 0.0),
            vec4(0.0, 1.0, 0.0, 0.0),
            vec4(0.0, 0.0, (far + near) / span, -1.0),
            vec4(0.0, 0.0, 2.0 * far * near / span, 0.0),
        )
    }

    #[test]
    fn far_ground_is_nearer_with_more_depth() {
        let lens = lens(3000.0, 400_000.0);
        let depth = |away: f32| {
            let place = reversed(lens) * vec4(0.0, 0.0, -away, 1.0);
            place.z / place.w
        };
        assert!((depth(3000.0) - 1.0).abs() < 1e-4);
        assert!(depth(400_000.0).abs() < 1e-4);
        assert!(depth(5000.0) > depth(50_000.0));
        let spot = Vec3::new(1.0, 2.0, -9000.0).extend(1.0);
        assert_eq!((reversed(lens) * spot).w, (lens * spot).w);
    }
}
