use crate::metal::commands::{Commands, PUSH_SLOT};
use crate::metal::device::Gpu;
use crate::metal::images::extent;
use crate::metal::pipeline::{Pipeline, constant_values, function, read};
use crate::metal::recorder::TABLE_SLOT;
use crate::metal::{RawDevice, RawTexture, failed, missing};
use crate::types::{BufferId, Format, ImageId, MeshPipeline, Overlay, PUSH_BYTES, PipelineId, Raster};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_metal::{
    MTLBlendFactor, MTLColorWriteMask, MTLCommandBuffer, MTLCommandEncoder, MTLCompareFunction,
    MTLDepthStencilDescriptor, MTLDepthStencilState, MTLDevice, MTLGPUFamily, MTLLoadAction,
    MTLMeshRenderPipelineDescriptor, MTLPipelineOption, MTLRenderCommandEncoder, MTLRenderPassDescriptor,
    MTLRenderPipelineState, MTLRenderStages, MTLSize, MTLStoreAction,
};
use std::ptr::NonNull;
use thrust_core::{Error, Result};

type Encoder = Retained<ProtocolObject<dyn MTLRenderCommandEncoder>>;

const STAGES: MTLRenderStages = MTLRenderStages::Mesh.union(MTLRenderStages::Fragment);

#[derive(Clone)]
pub(crate) struct Drawing {
    raw: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    depth: Option<Retained<ProtocolObject<dyn MTLDepthStencilState>>>,
    group: MTLSize,
}

#[derive(Clone, Copy)]
enum Groups {
    Count([u32; 2]),
    Indirect(BufferId, u64),
}

pub(crate) fn draws_meshes(device: &RawDevice) -> bool {
    [MTLGPUFamily::Apple7, MTLGPUFamily::Mac2]
        .into_iter()
        .any(|family| device.supportsFamily(family))
        && device.supportsFamily(MTLGPUFamily::Metal3)
}

fn foreign() -> Error {
    Error::new("gpu.pipeline", "the pipeline does not draw")
}

impl Gpu {
    fn compile_drawing(&self, desc: &MeshPipeline<'_>) -> Result<Pipeline> {
        if !draws_meshes(&self.device) {
            return Err(Error::new("gpu.mesh_shader", "the GPU has no mesh shaders"));
        }
        let values = constant_values(desc.constants);
        let (group, mesh) = read(desc.mesh)?;
        let (_, fragment) = read(desc.fragment)?;
        let info = MTLMeshRenderPipelineDescriptor::new();
        let mesh = function(&self.device, mesh, &values)?;
        let fragment = function(&self.device, fragment, &values)?;
        unsafe {
            info.setMeshFunction(Some(&mesh));
            info.setFragmentFunction(Some(&fragment));
        }
        let color = unsafe { info.colorAttachments().objectAtIndexedSubscript(0) };
        color.setPixelFormat(desc.color.raw());
        if desc.depth.is_some() {
            color.setWriteMask(MTLColorWriteMask::Red);
        } else {
            color.setBlendingEnabled(true);
            color.setSourceRGBBlendFactor(MTLBlendFactor::One);
            color.setDestinationRGBBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
            color.setSourceAlphaBlendFactor(MTLBlendFactor::Zero);
            color.setDestinationAlphaBlendFactor(if desc.keeps_alpha {
                MTLBlendFactor::One
            } else {
                MTLBlendFactor::OneMinusSourceAlpha
            });
        }
        if let Some(depth) = desc.depth {
            info.setDepthAttachmentPixelFormat(depth.raw());
        }
        let raw = self
            .device
            .newRenderPipelineStateWithMeshDescriptor_options_reflection_error(
                &info,
                MTLPipelineOption::empty(),
                None,
            )
            .map_err(failed("create mesh pipeline"))?;
        let depth = desc.depth.map(|_| self.nearest_wins()).transpose()?;
        Ok(Pipeline::Drawing(Drawing { raw, depth, group }))
    }

    fn nearest_wins(&self) -> Result<Retained<ProtocolObject<dyn MTLDepthStencilState>>> {
        let info = MTLDepthStencilDescriptor::new();
        info.setDepthCompareFunction(MTLCompareFunction::Greater);
        info.setDepthWriteEnabled(true);
        self.device
            .newDepthStencilStateWithDescriptor(&info)
            .ok_or_else(missing("a depth state"))
    }

    pub fn create_mesh_pipeline(&mut self, desc: &MeshPipeline<'_>) -> Result<PipelineId> {
        self.progress.expect(1);
        let pipeline = self.compile_drawing(desc)?;
        self.progress.finish_one();
        self.pipelines.push(pipeline);
        Ok(PipelineId(self.pipelines.len() as u32 - 1))
    }

    pub fn replace_mesh_pipeline(&mut self, id: PipelineId, desc: &MeshPipeline<'_>) -> Result<()> {
        let pipeline = self.compile_drawing(desc)?;
        self.wait_idle()?;
        self.pipelines[id.0 as usize] = pipeline;
        Ok(())
    }

    fn target(&self, id: ImageId) -> Result<(&RawTexture, Format)> {
        let image = &self.images[id.0 as usize];
        Ok((image.raw()?, image.desc.format))
    }
}

impl Commands<'_> {
    fn open_pass(
        &mut self,
        name: &'static str,
        color: ImageId,
        depth: Option<ImageId>,
        clear: bool,
        push: &[u8],
    ) -> Result<Encoder> {
        if push.len() > PUSH_BYTES as usize {
            let text = format!("{name}: {} bytes", push.len());
            return Err(Error::new("gpu.push_size", text));
        }
        let pass = MTLRenderPassDescriptor::new();
        let load = if clear {
            MTLLoadAction::Clear
        } else {
            MTLLoadAction::Load
        };
        let target = unsafe { pass.colorAttachments().objectAtIndexedSubscript(0) };
        target.setTexture(Some(self.gpu.target(color)?.0));
        target.setLoadAction(load);
        target.setStoreAction(MTLStoreAction::Store);
        if let Some(depth) = depth {
            let target = pass.depthAttachment();
            target.setTexture(Some(self.gpu.target(depth)?.0));
            target.setLoadAction(load);
            target.setStoreAction(MTLStoreAction::Store);
            target.setClearDepth(0.0);
        }
        self.record.end();
        let encoder = self
            .record
            .commands
            .renderCommandEncoderWithDescriptor(&pass)
            .ok_or_else(missing("a render encoder"))?;
        encoder.waitForFence_beforeStages(&self.record.fence, STAGES);
        self.gpu.residency.use_in_drawing(&encoder, STAGES);
        let mut words = [0u8; PUSH_BYTES as usize];
        words[..push.len()].copy_from_slice(push);
        let table = &self.gpu.table;
        unsafe {
            encoder.setMeshBuffer_offset_atIndex(Some(table), 0, TABLE_SLOT);
            encoder.setFragmentBuffer_offset_atIndex(Some(table), 0, TABLE_SLOT);
            encoder.setMeshBytes_length_atIndex(NonNull::from(&words).cast(), words.len(), PUSH_SLOT);
            encoder.setFragmentBytes_length_atIndex(NonNull::from(&words).cast(), words.len(), PUSH_SLOT);
        }
        self.start_drawing(name, &encoder);
        Ok(encoder)
    }

    fn close_pass(&mut self, encoder: &Encoder) {
        self.stop_drawing(encoder);
        encoder.updateFence_afterStages(&self.record.fence, STAGES);
        encoder.endEncoding();
    }

    fn draw(&self, encoder: &Encoder, pipeline: PipelineId, groups: Groups) -> Result<()> {
        let Pipeline::Drawing(pipeline) = &self.gpu.pipelines[pipeline.0 as usize] else {
            return Err(foreign());
        };
        encoder.setRenderPipelineState(&pipeline.raw);
        if let Some(depth) = &pipeline.depth {
            encoder.setDepthStencilState(Some(depth));
        }
        let none = extent(1, 1);
        match groups {
            Groups::Count(count) if count.contains(&0) => {}
            Groups::Count([x, y]) => encoder
                .drawMeshThreadgroups_threadsPerObjectThreadgroup_threadsPerMeshThreadgroup(
                    extent(x, y),
                    none,
                    pipeline.group,
                ),
            Groups::Indirect(buffer, offset) => unsafe {
                encoder.drawMeshThreadgroupsWithIndirectBuffer_indirectBufferOffset_threadsPerObjectThreadgroup_threadsPerMeshThreadgroup(
                    &self.gpu.buffer(buffer)?.raw,
                    offset as usize,
                    none,
                    pipeline.group,
                );
            },
        }
        Ok(())
    }

    pub fn draw_over(&mut self, pass: &Overlay<'_>) -> Result<()> {
        let encoder = self.open_pass(pass.name, pass.color, None, false, pass.push)?;
        limit(&encoder, pass.size);
        let drawn = self.draw(&encoder, pass.pipeline, Groups::Count(pass.groups));
        self.close_pass(&encoder);
        drawn
    }

    pub fn raster(&mut self, pass: &Raster<'_>) -> Result<()> {
        let encoder = self.open_pass(pass.name, pass.color, Some(pass.depth), pass.clear, pass.push)?;
        limit(&encoder, pass.size);
        let drawn = pass.draws.iter().try_for_each(|draw| {
            let groups = Groups::Indirect(pass.arguments, draw.arguments_offset);
            self.draw(&encoder, draw.pipeline, groups)
        });
        self.close_pass(&encoder);
        drawn
    }
}

fn limit(encoder: &Encoder, [width, height]: [u32; 2]) {
    encoder.setViewport(objc2_metal::MTLViewport {
        originX: 0.0,
        originY: 0.0,
        width: f64::from(width),
        height: f64::from(height),
        znear: 0.0,
        zfar: 1.0,
    });
    encoder.setScissorRect(objc2_metal::MTLScissorRect {
        x: 0,
        y: 0,
        width: width as usize,
        height: height as usize,
    });
}
