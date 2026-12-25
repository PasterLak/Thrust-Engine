use crate::commands::Commands;
use crate::device::{Gpu, PipelineId};
use crate::failed;
use crate::resources::{BufferId, Format, ImageId};
use ash::vk;
use thrust_core::{Error, Result};

pub struct MeshPipeline<'a> {
    pub mesh: &'a [u32],
    pub fragment: &'a [u32],
    pub color: Format,
    pub keeps_alpha: bool,
    pub depth: Option<Format>,
    pub constants: &'a [u32],
}

#[derive(Clone, Copy)]
pub struct MeshDraw {
    pub pipeline: PipelineId,
    pub arguments_offset: u64,
}

pub struct Overlay<'a> {
    pub name: &'static str,
    pub color: ImageId,
    pub size: [u32; 2],
    pub push: &'a [u8],
    pub pipeline: PipelineId,
    pub groups: [u32; 2],
}

pub struct Raster<'a> {
    pub name: &'static str,
    pub color: ImageId,
    pub depth: ImageId,
    pub size: [u32; 2],
    pub clear: bool,
    pub push: &'a [u8],
    pub arguments: BufferId,
    pub draws: &'a [MeshDraw],
}

fn missing() -> Error {
    Error::new("gpu.mesh_shader", "the GPU has no VK_EXT_mesh_shader")
}

impl Gpu {
    fn compile_mesh_pipeline(&self, desc: &MeshPipeline<'_>) -> Result<vk::Pipeline> {
        if self.context.mesh.is_none() {
            return Err(missing());
        }
        self.progress.expect(1);
        let device = &self.context.device;
        let module = |code: &[u32]| {
            let info = vk::ShaderModuleCreateInfo::default().code(code);
            unsafe { device.create_shader_module(&info, None) }.map_err(failed("create shader"))
        };
        let entries: Vec<_> = (0..desc.constants.len() as u32)
            .map(|id| vk::SpecializationMapEntry {
                constant_id: id,
                offset: id * 4,
                size: 4,
            })
            .collect();
        let special = vk::SpecializationInfo::default()
            .map_entries(&entries)
            .data(bytemuck::cast_slice(desc.constants));
        let modules = [module(desc.mesh)?, module(desc.fragment)?];
        let stage = |flag, module| {
            vk::PipelineShaderStageCreateInfo::default()
                .stage(flag)
                .module(module)
                .name(c"main")
                .specialization_info(&special)
        };
        let stages = [
            stage(vk::ShaderStageFlags::MESH_EXT, modules[0]),
            stage(vk::ShaderStageFlags::FRAGMENT, modules[1]),
        ];
        let colors = [desc.color.raw()];
        let mut targets = vk::PipelineRenderingCreateInfo::default()
            .color_attachment_formats(&colors)
            .depth_attachment_format(desc.depth.map_or(vk::Format::UNDEFINED, Format::raw));
        let viewport = vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1);
        let faces = vk::PipelineRasterizationStateCreateInfo::default()
            .cull_mode(vk::CullModeFlags::NONE)
            .line_width(1.0);
        let samples = vk::PipelineMultisampleStateCreateInfo::default()
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);
        let depth = vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(desc.depth.is_some())
            .depth_write_enable(desc.depth.is_some())
            .depth_compare_op(vk::CompareOp::GREATER);
        let mut over = vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(true)
            .src_color_blend_factor(vk::BlendFactor::ONE)
            .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .color_blend_op(vk::BlendOp::ADD)
            .src_alpha_blend_factor(vk::BlendFactor::ZERO)
            .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .alpha_blend_op(vk::BlendOp::ADD)
            .color_write_mask(vk::ColorComponentFlags::RGBA);
        let replace =
            vk::PipelineColorBlendAttachmentState::default().color_write_mask(vk::ColorComponentFlags::R);
        if desc.keeps_alpha {
            over = over.dst_alpha_blend_factor(vk::BlendFactor::ONE);
        }
        let masks = [if desc.depth.is_some() { replace } else { over }];
        let blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&masks);
        let dynamic = vk::PipelineDynamicStateCreateInfo::default()
            .dynamic_states(&[vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR]);
        let info = [vk::GraphicsPipelineCreateInfo::default()
            .stages(&stages)
            .viewport_state(&viewport)
            .rasterization_state(&faces)
            .multisample_state(&samples)
            .depth_stencil_state(&depth)
            .color_blend_state(&blend)
            .dynamic_state(&dynamic)
            .layout(self.layout)
            .push_next(&mut targets)];
        let created = unsafe { device.create_graphics_pipelines(self.pipeline_cache, &info, None) };
        for module in modules {
            unsafe { device.destroy_shader_module(module, None) };
        }
        self.progress.finish_one();
        Ok(created.map_err(|(_, error)| failed("create mesh pipeline")(error))?[0])
    }

    pub fn create_mesh_pipeline(&mut self, desc: &MeshPipeline<'_>) -> Result<PipelineId> {
        let pipeline = self.compile_mesh_pipeline(desc)?;
        self.pipelines.push(pipeline);
        Ok(PipelineId(self.pipelines.len() as u32 - 1))
    }

    pub fn replace_mesh_pipeline(&mut self, id: PipelineId, desc: &MeshPipeline<'_>) -> Result<()> {
        let pipeline = self.compile_mesh_pipeline(desc)?;
        self.swap_pipelines(&[id], &[pipeline])
    }
}

impl Commands<'_> {
    pub fn draw_over(&mut self, pass: &Overlay<'_>) -> Result<()> {
        let gpu = &*self.gpu;
        let mesh = gpu.context.mesh.as_ref().ok_or_else(missing)?;
        let colors = [vk::RenderingAttachmentInfo::default()
            .image_view(gpu.images[pass.color.0 as usize].view)
            .image_layout(vk::ImageLayout::GENERAL)
            .load_op(vk::AttachmentLoadOp::LOAD)
            .store_op(vk::AttachmentStoreOp::STORE)];
        let [width, height] = pass.size;
        let area = vk::Rect2D {
            offset: vk::Offset2D::default(),
            extent: vk::Extent2D { width, height },
        };
        let info = vk::RenderingInfo::default()
            .render_area(area)
            .layer_count(1)
            .color_attachments(&colors);
        let viewport = [vk::Viewport {
            width: width as f32,
            height: height as f32,
            max_depth: 1.0,
            ..vk::Viewport::default()
        }];
        let pipeline = gpu.pipelines[pass.pipeline.0 as usize];
        self.timed(pass.name, |device, raw| unsafe {
            device.cmd_begin_rendering(raw, &info);
            device.cmd_set_viewport(raw, 0, &viewport);
            device.cmd_set_scissor(raw, 0, &[area]);
            device.cmd_push_constants(raw, gpu.layout, gpu.context.shader_stages(), 0, pass.push);
            device.cmd_bind_pipeline(raw, vk::PipelineBindPoint::GRAPHICS, pipeline);
            mesh.cmd_draw_mesh_tasks(raw, pass.groups[0], pass.groups[1], 1);
            device.cmd_end_rendering(raw);
        });
        Ok(())
    }

    pub fn raster(&mut self, pass: &Raster<'_>) -> Result<()> {
        let gpu = &*self.gpu;
        let mesh = gpu.context.mesh.as_ref().ok_or_else(missing)?;
        let arguments = gpu.buffer(pass.arguments)?.raw;
        let load = if pass.clear {
            vk::AttachmentLoadOp::CLEAR
        } else {
            vk::AttachmentLoadOp::LOAD
        };
        let attachment = |id: ImageId| {
            vk::RenderingAttachmentInfo::default()
                .image_view(gpu.images[id.0 as usize].view)
                .image_layout(vk::ImageLayout::GENERAL)
                .load_op(load)
                .store_op(vk::AttachmentStoreOp::STORE)
        };
        let colors = [attachment(pass.color)];
        let depth = attachment(pass.depth);
        let [width, height] = pass.size;
        let area = vk::Rect2D {
            offset: vk::Offset2D::default(),
            extent: vk::Extent2D { width, height },
        };
        let info = vk::RenderingInfo::default()
            .render_area(area)
            .layer_count(1)
            .color_attachments(&colors)
            .depth_attachment(&depth);
        let viewport = [vk::Viewport {
            x: 0.0,
            y: 0.0,
            width: width as f32,
            height: height as f32,
            min_depth: 0.0,
            max_depth: 1.0,
        }];
        self.timed(pass.name, |device, raw| unsafe {
            device.cmd_begin_rendering(raw, &info);
            device.cmd_set_viewport(raw, 0, &viewport);
            device.cmd_set_scissor(raw, 0, &[area]);
            device.cmd_push_constants(raw, gpu.layout, gpu.context.shader_stages(), 0, pass.push);
            for draw in pass.draws {
                let pipeline = gpu.pipelines[draw.pipeline.0 as usize];
                device.cmd_bind_pipeline(raw, vk::PipelineBindPoint::GRAPHICS, pipeline);
                mesh.cmd_draw_mesh_tasks_indirect(raw, arguments, draw.arguments_offset, 1, 12);
            }
            device.cmd_end_rendering(raw);
        });
        Ok(())
    }
}
