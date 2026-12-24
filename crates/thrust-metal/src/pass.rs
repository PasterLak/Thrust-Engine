#![allow(unsafe_code)]

use crate::backend::{Buffer, Metal};
use crate::pipelines::{Pipeline, Pipelines};
use crate::targets::RawTexture;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_metal::{MTLIndexType, MTLPrimitiveType, MTLRenderCommandEncoder};
use std::ptr::NonNull;
use thrust_core::bytemuck::{self, NoUninit, Pod, Zeroable};
use thrust_raster::backend::{Batch, Frame, INDEX, Look};

pub(crate) type Encoder = Retained<ProtocolObject<dyn MTLRenderCommandEncoder>>;

#[derive(Clone, Copy)]
#[repr(usize)]
pub(crate) enum Slot {
    Frame,
    Vertices,
    Visible,
    Influences,
    Actor,
    Cascade,
    Surface,
    Lamps,
    Texel,
}

#[derive(Clone, Copy)]
#[repr(usize)]
pub(crate) enum Unit {
    Albedo,
    Arm,
    Normal,
    Sky,
    Shadow,
    Cells,
    Instances,
    Bones,
    Morphs,
    Source,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct ActorData {
    morphs: [i32; 4],
    first_vertex: u32,
    influences: u32,
    padding: [u32; 2],
}

pub(crate) struct Pass<'a> {
    pub encoder: &'a Encoder,
    pub frame: &'a Frame<'a, Metal>,
    pub pipelines: &'a Pipelines,
    pub shadow: bool,
}

pub(crate) fn vertex_bytes<T: NoUninit>(encoder: &Encoder, slot: Slot, value: &T) {
    let bytes = NonNull::from(bytemuck::bytes_of(value)).cast();
    unsafe { encoder.setVertexBytes_length_atIndex(bytes, size_of::<T>(), slot as usize) };
}

pub(crate) fn fragment_bytes<T: NoUninit>(encoder: &Encoder, slot: Slot, value: &T) {
    let bytes = NonNull::from(bytemuck::bytes_of(value)).cast();
    unsafe { encoder.setFragmentBytes_length_atIndex(bytes, size_of::<T>(), slot as usize) };
}

pub(crate) fn fragment_texture(encoder: &Encoder, unit: Unit, texture: &RawTexture) {
    unsafe { encoder.setFragmentTexture_atIndex(Some(texture), unit as usize) };
}

pub(crate) fn screen(encoder: &Encoder, pipeline: &Pipeline) {
    encoder.setRenderPipelineState(pipeline);
    unsafe { encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3) };
}

impl Pass<'_> {
    pub fn bind(&self) {
        let (encoder, frame) = (self.encoder, self.frame);
        let vertex = |slot: Slot, buffer: &Buffer| unsafe {
            encoder.setVertexBuffer_offset_atIndex(Some(&buffer.raw), 0, slot as usize);
        };
        vertex(Slot::Frame, frame.frame());
        vertex(Slot::Vertices, frame.vertices());
        vertex(Slot::Visible, frame.visible());
        vertex(Slot::Influences, frame.influences());
        let [bones, morphs] = frame.bones_and_morphs();
        for (unit, texture) in [
            (Unit::Instances, frame.instances()),
            (Unit::Bones, bones),
            (Unit::Morphs, morphs),
        ] {
            unsafe { encoder.setVertexTexture_atIndex(Some(&texture.raw), unit as usize) };
        }
        unsafe {
            encoder.setFragmentSamplerState_atIndex(Some(&self.pipelines.sampler), 0);
        }
        if !self.shadow {
            for (slot, buffer) in [(Slot::Frame, frame.frame()), (Slot::Lamps, frame.lamps())] {
                unsafe { encoder.setFragmentBuffer_offset_atIndex(Some(&buffer.raw), 0, slot as usize) };
            }
            fragment_texture(encoder, Unit::Sky, &frame.sky().raw);
            fragment_texture(encoder, Unit::Cells, &frame.cells().raw);
        }
    }

    pub fn draw(&self, view: usize, water: bool) {
        let mut look: Option<Look> = None;
        let mut material = None;
        for batch in self.frame.batches(view, water) {
            let part = batch.part;
            if look != Some(part.look) {
                look = Some(part.look);
                self.encoder.setRenderPipelineState(if self.shadow {
                    self.pipelines.shadow_of(part.look)
                } else {
                    self.pipelines.of(part.look)
                });
            }
            let textured = !self.shadow || part.look.cutout;
            if textured && material != Some(part.material) {
                if material.is_none() {
                    self.bind_surfaces(part.material);
                }
                material = Some(part.material);
                self.bind_material(part.material);
            }
            self.draw_batch(&batch);
        }
    }

    pub fn draw_early(&self) {
        let mut skinned = None;
        for batch in self.frame.batches(0, false) {
            let look = batch.part.look;
            let Some(pipeline) = self.pipelines.early_of(look) else {
                continue;
            };
            if skinned != Some(look.skinned) {
                skinned = Some(look.skinned);
                self.encoder.setRenderPipelineState(pipeline);
            }
            self.draw_batch(&batch);
        }
    }

    fn bind_surfaces(&self, material: u32) {
        let (surfaces, offset, _) = self.frame.surface(material);
        let slot = Slot::Surface as usize;
        unsafe {
            self.encoder
                .setFragmentBuffer_offset_atIndex(Some(&surfaces.raw), offset, slot);
        }
    }

    fn bind_material(&self, material: u32) {
        let (_, offset, _) = self.frame.surface(material);
        unsafe {
            self.encoder
                .setFragmentBufferOffset_atIndex(offset, Slot::Surface as usize);
        }
        let [albedo, arm, normal] = self.frame.textures(material);
        fragment_texture(self.encoder, Unit::Albedo, &albedo.raw);
        if !self.shadow {
            fragment_texture(self.encoder, Unit::Arm, &arm.raw);
            fragment_texture(self.encoder, Unit::Normal, &normal.raw);
        }
    }

    fn draw_batch(&self, batch: &Batch) {
        let part = batch.part;
        if part.look.skinned {
            let actor = ActorData {
                morphs: part.morphs,
                first_vertex: part.first_vertex,
                influences: part.influences,
                padding: [0; 2],
            };
            vertex_bytes(self.encoder, Slot::Actor, &actor);
        }
        let kind = if part.wide {
            MTLIndexType::UInt32
        } else {
            MTLIndexType::UInt16
        };
        unsafe {
            self.encoder
                .drawIndexedPrimitives_indexCount_indexType_indexBuffer_indexBufferOffset_instanceCount_baseVertex_baseInstance(
                    MTLPrimitiveType::Triangle,
                    part.indices as usize,
                    kind,
                    &self.frame.indices().raw,
                    part.first_index as usize * INDEX,
                    batch.count as usize,
                    part.first_vertex as isize,
                    batch.start as usize,
                );
        }
    }
}
