#![allow(unsafe_code)]

use crate::backend::{Buffer, Metal};
use crate::pipelines::{Pipeline, Sampler};
use crate::targets::RawTexture;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_metal::{MTLIndexType, MTLPrimitiveType, MTLRenderCommandEncoder, MTLWinding};
use std::ptr::NonNull;
use thrust_core::bytemuck::{self, NoUninit, Pod, Zeroable};
use thrust_raster::backend::{Batch, Frame, INDEX, Part, Step};

pub(crate) type Encoder = Retained<ProtocolObject<dyn MTLRenderCommandEncoder>>;

#[derive(Clone, Copy)]
#[repr(usize)]
pub(crate) enum Slot {
    Frame,
    Vertices,
    Visible,
    Influences,
    Actor,
    Lens,
    Surface,
    Lamps,
    Texel,
    Paint,
    Board,
    Patch,
    Globes,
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
    Shelter,
    Probe,
    Mirror,
    LampShadow,
    FarShade,
    Occlusion,
    Depth,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct ActorData {
    morphs: [i32; 4],
    first_vertex: u32,
    influences: u32,
    padding: [u32; 2],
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

pub(crate) fn bind_frame(encoder: &Encoder, frame: &Frame<Metal>, sampler: &Sampler) {
    let vertex = |slot: Slot, buffer: &Buffer| unsafe {
        encoder.setVertexBuffer_offset_atIndex(Some(&buffer.raw), 0, slot as usize);
    };
    let fragment = |slot: Slot, buffer: &Buffer| unsafe {
        encoder.setFragmentBuffer_offset_atIndex(Some(&buffer.raw), 0, slot as usize);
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
    unsafe { encoder.setFragmentSamplerState_atIndex(Some(sampler), 0) };
    fragment(Slot::Frame, frame.frame());
    fragment(Slot::Lamps, frame.lamps());
    fragment(Slot::Globes, frame.globes());
    fragment(Slot::Surface, frame.surface(0).0);
    fragment_texture(encoder, Unit::Sky, &frame.sky().raw);
    fragment_texture(encoder, Unit::Cells, &frame.cells().raw);
    fragment_texture(encoder, Unit::Shelter, &frame.shelter().raw);
    encoder.setFrontFacingWinding(MTLWinding::CounterClockwise);
}

pub(crate) fn throw_specks(encoder: &Encoder, pipeline: &Pipeline, pool: [&Buffer; 2], sizes: [usize; 2]) {
    let [corners, count] = sizes;
    encoder.setRenderPipelineState(pipeline);
    for (buffer, slot) in pool.into_iter().zip([Slot::Vertices, Slot::Visible]) {
        unsafe { encoder.setVertexBuffer_offset_atIndex(Some(&buffer.raw), 0, slot as usize) };
    }
    unsafe {
        encoder.drawPrimitives_vertexStart_vertexCount_instanceCount(
            MTLPrimitiveType::TriangleStrip,
            0,
            corners,
            count,
        );
    }
}

pub(crate) fn bind_material(encoder: &Encoder, frame: &Frame<Metal>, step: Step, material: u32) {
    let (_, offset, _) = frame.surface(material);
    unsafe { encoder.setFragmentBufferOffset_atIndex(offset, Slot::Surface as usize) };
    let [albedo, arm, normal] = frame.textures(material);
    fragment_texture(encoder, Unit::Albedo, &albedo.raw);
    if !step.depth_only() {
        fragment_texture(encoder, Unit::Arm, &arm.raw);
        fragment_texture(encoder, Unit::Normal, &normal.raw);
    }
}

pub(crate) fn draw_quads(encoder: &Encoder, count: u32) {
    unsafe {
        encoder.drawPrimitives_vertexStart_vertexCount_instanceCount(
            MTLPrimitiveType::TriangleStrip,
            0,
            4,
            count as usize,
        );
    }
}

pub(crate) fn draw_batch(encoder: &Encoder, frame: &Frame<Metal>, batch: &Batch) {
    let part = batch.part;
    if part.look.skinned {
        let actor = ActorData {
            morphs: part.morphs,
            first_vertex: part.first_vertex,
            influences: part.influences,
            padding: [0; 2],
        };
        vertex_bytes(encoder, Slot::Actor, &actor);
    }
    draw_part(encoder, frame, part, batch.start, batch.count);
}

pub(crate) fn draw_part(encoder: &Encoder, frame: &Frame<Metal>, part: &Part, first: u32, count: u32) {
    let kind = if part.wide {
        MTLIndexType::UInt32
    } else {
        MTLIndexType::UInt16
    };
    unsafe {
        encoder
            .drawIndexedPrimitives_indexCount_indexType_indexBuffer_indexBufferOffset_instanceCount_baseVertex_baseInstance(
                MTLPrimitiveType::Triangle,
                part.indices as usize,
                kind,
                &frame.indices().raw,
                part.first_index as usize * INDEX,
                count as usize,
                part.first_vertex as isize,
                first as usize,
            );
    }
}
