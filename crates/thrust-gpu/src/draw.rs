use crate::commands::Commands;
use crate::device::{Gpu, PUSH_BYTES, PipelineId};
use crate::failed;
use crate::resources::{BufferId, Format, ImageId};
use ash::vk;
use thrust_core::{Error, Result, parallel};

const COMMAND_BYTES: u32 = size_of::<vk::DrawIndexedIndirectCommand>() as u32;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cull {
    None,
    Front,
    Back,
}

pub struct RasterPipeline<'a> {
    pub vertex: &'a [u32],
    pub fragment: Option<&'a [u32]>,
    pub color: Option<Format>,
    pub depth: Format,
    pub cull: Cull,
    pub slope_bias: f32,
    pub clamp: bool,
}

pub struct RasterPass {
    pub name: &'static str,
    pub color: Option<ImageId>,
    pub depth: ImageId,
    pub size: [u32; 2],
    pub clear: bool,
    pub indices: BufferId,
}

pub struct IndirectDraw<'a> {
    pub pipeline: PipelineId,
    pub push: &'a [u8],
    pub commands: BufferId,
    pub first: u32,
    pub count: u32,
}

pub struct Draws<'a> {
    gpu: &'a Gpu,
    raw: vk::CommandBuffer,
}

impl Gpu {
    pub fn create_raster_pipelines(
        &mut self,
        descriptions: &[RasterPipeline<'_>],
        constants: &[u32],
    ) -> Result<Vec<PipelineId>> {
        let first = self.pipelines.len() as u32;
        let (device, layout, store) = (&self.context.device, self.layout, self.pipeline_cache);
        let progress = &*self.progress;
        progress.expect(descriptions.len());
        let created = parallel::map(descriptions, |desc| {
            let created = create_pipeline(device, layout, store, desc, constants);
            progress.finish_one();
            created
        })?;
        self.pipelines.extend(created);
        Ok((first..self.pipelines.len() as u32).map(PipelineId).collect())
    }
}

impl Commands<'_> {
    pub fn draw_indexed(
        &mut self,
        pass: &RasterPass,
        record: impl FnOnce(&Draws<'_>) -> Result<()>,
    ) -> Result<()> {
        let indices = self.gpu.buffer(pass.indices)?.raw;
        let load = if pass.clear {
            vk::AttachmentLoadOp::CLEAR
        } else {
            vk::AttachmentLoadOp::LOAD
        };
        let attach = |image: ImageId| {
            vk::RenderingAttachmentInfo::default()
                .image_view(self.gpu.images[image.0 as usize].view)
                .image_layout(vk::ImageLayout::GENERAL)
                .load_op(load)
                .store_op(vk::AttachmentStoreOp::STORE)
        };
        let color = pass.color.map(attach);
        let depth = attach(pass.depth);
        let info = vk::RenderingInfo::default()
            .render_area(rectangle([0, 0, pass.size[0], pass.size[1]]))
            .layer_count(1)
            .color_attachments(color.as_slice())
            .depth_attachment(&depth);
        let gpu = &*self.gpu;
        let mut result = Ok(());
        self.timed(pass.name, |device, raw| {
            unsafe {
                device.cmd_begin_rendering(raw, &info);
                device.cmd_bind_index_buffer(raw, indices, 0, vk::IndexType::UINT32);
            }
            let drawing = Draws { gpu, raw };
            drawing.area([0, 0, pass.size[0], pass.size[1]]);
            result = record(&drawing);
            unsafe { device.cmd_end_rendering(raw) };
        });
        result
    }
}

impl Draws<'_> {
    pub fn area(&self, area: [u32; 4]) {
        let [x, y, width, height] = area.map(|side| side as f32);
        let viewport = [vk::Viewport {
            x,
            y,
            width,
            height,
            min_depth: 0.0,
            max_depth: 1.0,
        }];
        let device = &self.gpu.context.device;
        unsafe {
            device.cmd_set_viewport(self.raw, 0, &viewport);
            device.cmd_set_scissor(self.raw, 0, &[rectangle(area)]);
        }
    }

    pub fn clear_depth(&self, area: [u32; 4]) {
        let clear = [vk::ClearAttachment::default().aspect_mask(vk::ImageAspectFlags::DEPTH)];
        let place = [vk::ClearRect {
            rect: rectangle(area),
            base_array_layer: 0,
            layer_count: 1,
        }];
        unsafe {
            self.gpu
                .context
                .device
                .cmd_clear_attachments(self.raw, &clear, &place);
        }
    }

    pub fn draw(&self, draw: &IndirectDraw<'_>) -> Result<()> {
        if draw.push.len() > PUSH_BYTES as usize {
            return Err(Error::new("gpu.push_size", format!("{} bytes", draw.push.len())));
        }
        let commands = self.gpu.buffer(draw.commands)?;
        let offset = u64::from(draw.first) * u64::from(COMMAND_BYTES);
        let end = offset + u64::from(draw.count) * u64::from(COMMAND_BYTES);
        if end > commands.size {
            return Err(Error::new("gpu.draw_range", "indirect draws leave their buffer"));
        }
        let device = &self.gpu.context.device;
        let stages = self.gpu.context.shader_stages();
        let pipeline = self.gpu.pipelines[draw.pipeline.0 as usize];
        unsafe {
            device.cmd_bind_pipeline(self.raw, vk::PipelineBindPoint::GRAPHICS, pipeline);
            device.cmd_push_constants(self.raw, self.gpu.layout, stages, 0, draw.push);
            device.cmd_draw_indexed_indirect(self.raw, commands.raw, offset, draw.count, COMMAND_BYTES);
        }
        Ok(())
    }
}

fn rectangle([x, y, width, height]: [u32; 4]) -> vk::Rect2D {
    vk::Rect2D {
        offset: vk::Offset2D {
            x: x as i32,
            y: y as i32,
        },
        extent: vk::Extent2D { width, height },
    }
}

fn create_pipeline(
    device: &ash::Device,
    layout: vk::PipelineLayout,
    store: vk::PipelineCache,
    desc: &RasterPipeline<'_>,
    constants: &[u32],
) -> Result<vk::Pipeline> {
    let entries: Vec<_> = (0..constants.len() as u32)
        .map(|id| vk::SpecializationMapEntry {
            constant_id: id,
            offset: id * 4,
            size: 4,
        })
        .collect();
    let special = vk::SpecializationInfo::default()
        .map_entries(&entries)
        .data(bytemuck::cast_slice(constants));
    let mut modules = Vec::with_capacity(2);
    let mut stages = Vec::with_capacity(2);
    let sources = [
        (vk::ShaderStageFlags::VERTEX, Some(desc.vertex)),
        (vk::ShaderStageFlags::FRAGMENT, desc.fragment),
    ];
    for (stage, code) in sources {
        let Some(code) = code else { continue };
        let info = vk::ShaderModuleCreateInfo::default().code(code);
        let module = unsafe { device.create_shader_module(&info, None) }.map_err(failed("create shader"))?;
        modules.push(module);
        stages.push(
            vk::PipelineShaderStageCreateInfo::default()
                .stage(stage)
                .module(module)
                .name(c"main")
                .specialization_info(&special),
        );
    }
    let input = vk::PipelineVertexInputStateCreateInfo::default();
    let assembly =
        vk::PipelineInputAssemblyStateCreateInfo::default().topology(vk::PrimitiveTopology::TRIANGLE_LIST);
    let viewport = vk::PipelineViewportStateCreateInfo::default()
        .viewport_count(1)
        .scissor_count(1);
    let raster = vk::PipelineRasterizationStateCreateInfo::default()
        .depth_clamp_enable(desc.clamp)
        .cull_mode(match desc.cull {
            Cull::None => vk::CullModeFlags::NONE,
            Cull::Front => vk::CullModeFlags::FRONT,
            Cull::Back => vk::CullModeFlags::BACK,
        })
        .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
        .depth_bias_enable(desc.slope_bias != 0.0)
        .depth_bias_slope_factor(-desc.slope_bias)
        .line_width(1.0);
    let samples =
        vk::PipelineMultisampleStateCreateInfo::default().rasterization_samples(vk::SampleCountFlags::TYPE_1);
    let depth = vk::PipelineDepthStencilStateCreateInfo::default()
        .depth_test_enable(true)
        .depth_write_enable(true)
        .depth_compare_op(vk::CompareOp::GREATER);
    let targets =
        [vk::PipelineColorBlendAttachmentState::default().color_write_mask(vk::ColorComponentFlags::RGBA)];
    let formats = desc.color.map(Format::raw);
    let blend = vk::PipelineColorBlendStateCreateInfo::default()
        .attachments(&targets[..usize::from(formats.is_some())]);
    let states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
    let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&states);
    let mut rendering = vk::PipelineRenderingCreateInfo::default()
        .color_attachment_formats(formats.as_slice())
        .depth_attachment_format(desc.depth.raw());
    let info = [vk::GraphicsPipelineCreateInfo::default()
        .stages(&stages)
        .vertex_input_state(&input)
        .input_assembly_state(&assembly)
        .viewport_state(&viewport)
        .rasterization_state(&raster)
        .multisample_state(&samples)
        .depth_stencil_state(&depth)
        .color_blend_state(&blend)
        .dynamic_state(&dynamic)
        .layout(layout)
        .push_next(&mut rendering)];
    let result = unsafe { device.create_graphics_pipelines(store, &info, None) };
    for module in modules {
        unsafe { device.destroy_shader_module(module, None) };
    }
    Ok(result.map_err(|(_, error)| failed("create raster pipeline")(error))?[0])
}
