use crate::commands::Commands;
use crate::device::{Gpu, PipelineId};
use crate::failed;
use crate::resources::{BufferId, Format, ImageId};
use ash::vk;
use bytemuck::Pod;
use thrust_core::{Error, Result};

pub struct MeshPipeline<'a> {
    pub mesh: &'a [u32],
    pub fragment: &'a [u32],
    pub color: Option<Format>,
    pub keeps_alpha: bool,
    pub depth: Option<Format>,
    pub constants: &'a [u32],
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Blend {
    #[default]
    Over,
    Cover,
    Screen,
    Scale,
}

pub struct DrawPipeline<'a> {
    pub vertex: &'a [u32],
    pub fragment: &'a [u32],
    pub color: Format,
    pub blend: Blend,
}

pub struct Drawing<'a> {
    pub name: &'static str,
    pub pipeline: PipelineId,
    pub color: ImageId,
    pub size: [u32; 2],
    pub clear: bool,
    pub push: &'a [u8],
    pub vertices: u32,
    pub instances: u32,
}

struct Recipe<'a> {
    first: (vk::ShaderStageFlags, &'a [u32]),
    fragment: &'a [u32],
    color: Option<Format>,
    depth: Option<Format>,
    blend: Blend,
    constants: &'a [u32],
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
    pub color: Option<ImageId>,
    pub depth: ImageId,
    pub size: [u32; 2],
    pub clear: bool,
    pub push: &'a [u8],
    pub arguments: BufferId,
    pub draws: &'a [MeshDraw],
}

pub struct Tiles {
    pub name: &'static str,
    pub depth: ImageId,
    pub size: [u32; 2],
    pub arguments: BufferId,
}

pub struct Tile<P> {
    pub area: [u32; 4],
    pub push: P,
    pub draws: [MeshDraw; 2],
}

fn missing() -> Error {
    Error::new("gpu.mesh_shader", "the GPU has no VK_EXT_mesh_shader")
}

fn mixing(blend: Blend) -> vk::PipelineColorBlendAttachmentState {
    use vk::BlendFactor as Factor;
    let (source, target, kept) = match blend {
        Blend::Over => (Factor::ONE, Factor::ONE_MINUS_SRC_ALPHA, Factor::ONE),
        Blend::Cover => (
            Factor::ONE,
            Factor::ONE_MINUS_SRC_ALPHA,
            Factor::ONE_MINUS_SRC_ALPHA,
        ),
        Blend::Screen => (Factor::ONE_MINUS_DST_COLOR, Factor::ONE, Factor::ONE),
        Blend::Scale => (Factor::ZERO, Factor::SRC_COLOR, Factor::ONE),
    };
    vk::PipelineColorBlendAttachmentState::default()
        .blend_enable(true)
        .src_color_blend_factor(source)
        .dst_color_blend_factor(target)
        .src_alpha_blend_factor(Factor::ZERO)
        .dst_alpha_blend_factor(kept)
        .color_write_mask(vk::ColorComponentFlags::RGBA)
}

fn whole([width, height]: [u32; 2]) -> (vk::Rect2D, [vk::Viewport; 1]) {
    part([0, 0, width, height])
}

fn part([x, y, width, height]: [u32; 4]) -> (vk::Rect2D, [vk::Viewport; 1]) {
    let area = vk::Rect2D {
        offset: vk::Offset2D {
            x: x as i32,
            y: y as i32,
        },
        extent: vk::Extent2D { width, height },
    };
    let viewport = vk::Viewport {
        x: x as f32,
        y: y as f32,
        width: width as f32,
        height: height as f32,
        min_depth: 0.0,
        max_depth: 1.0,
    };
    (area, [viewport])
}

impl Gpu {
    fn compile_mesh_pipeline(&self, desc: &MeshPipeline<'_>) -> Result<vk::Pipeline> {
        if self.context.mesh.is_none() {
            return Err(missing());
        }
        self.compile_drawing(&Recipe {
            first: (vk::ShaderStageFlags::MESH_EXT, desc.mesh),
            fragment: desc.fragment,
            color: desc.color,
            depth: desc.depth,
            blend: if desc.keeps_alpha {
                Blend::Over
            } else {
                Blend::Cover
            },
            constants: desc.constants,
        })
    }

    fn compile_draw_pipeline(&self, desc: &DrawPipeline<'_>) -> Result<vk::Pipeline> {
        self.compile_drawing(&Recipe {
            first: (vk::ShaderStageFlags::VERTEX, desc.vertex),
            fragment: desc.fragment,
            color: Some(desc.color),
            depth: None,
            blend: desc.blend,
            constants: &[],
        })
    }

    fn compile_drawing(&self, desc: &Recipe<'_>) -> Result<vk::Pipeline> {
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
        let modules = [module(desc.first.1)?, module(desc.fragment)?];
        let stage = |flag, module| {
            vk::PipelineShaderStageCreateInfo::default()
                .stage(flag)
                .module(module)
                .name(c"main")
                .specialization_info(&special)
        };
        let stages = [
            stage(desc.first.0, modules[0]),
            stage(vk::ShaderStageFlags::FRAGMENT, modules[1]),
        ];
        let colors: Vec<_> = desc.color.iter().map(|format| format.raw()).collect();
        let mut targets = vk::PipelineRenderingCreateInfo::default()
            .color_attachment_formats(&colors)
            .depth_attachment_format(desc.depth.map_or(vk::Format::UNDEFINED, Format::raw));
        let viewport = vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1);
        let faces = vk::PipelineRasterizationStateCreateInfo::default()
            .cull_mode(vk::CullModeFlags::NONE)
            .depth_clamp_enable(desc.color.is_none())
            .line_width(1.0);
        let samples = vk::PipelineMultisampleStateCreateInfo::default()
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);
        let depth = vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(desc.depth.is_some())
            .depth_write_enable(desc.depth.is_some())
            .depth_compare_op(vk::CompareOp::GREATER);
        let mixed = if desc.depth.is_some() {
            vk::PipelineColorBlendAttachmentState::default().color_write_mask(vk::ColorComponentFlags::R)
        } else {
            mixing(desc.blend)
        };
        let attachments = [mixed];
        let blend =
            vk::PipelineColorBlendStateCreateInfo::default().attachments(&attachments[..colors.len()]);
        let points = vk::PipelineVertexInputStateCreateInfo::default();
        let corners = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
        let dynamic = vk::PipelineDynamicStateCreateInfo::default()
            .dynamic_states(&[vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR]);
        let mut feedback = vk::PipelineCreationFeedback::default();
        let mut report =
            vk::PipelineCreationFeedbackCreateInfo::default().pipeline_creation_feedback(&mut feedback);
        let info = [vk::GraphicsPipelineCreateInfo::default()
            .stages(&stages)
            .vertex_input_state(&points)
            .input_assembly_state(&corners)
            .viewport_state(&viewport)
            .rasterization_state(&faces)
            .multisample_state(&samples)
            .depth_stencil_state(&depth)
            .color_blend_state(&blend)
            .dynamic_state(&dynamic)
            .layout(self.layout)
            .push_next(&mut targets)
            .push_next(&mut report)];
        let created = unsafe { device.create_graphics_pipelines(self.pipeline_cache, &info, None) };
        for module in modules {
            unsafe { device.destroy_shader_module(module, None) };
        }
        self.progress.note(feedback);
        self.progress.finish_one();
        Ok(created.map_err(|(_, error)| failed("create drawing pipeline")(error))?[0])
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

    pub fn create_draw_pipeline(&mut self, desc: &DrawPipeline<'_>) -> Result<PipelineId> {
        let pipeline = self.compile_draw_pipeline(desc)?;
        self.pipelines.push(pipeline);
        Ok(PipelineId(self.pipelines.len() as u32 - 1))
    }

    pub fn replace_draw_pipeline(&mut self, id: PipelineId, desc: &DrawPipeline<'_>) -> Result<()> {
        let pipeline = self.compile_draw_pipeline(desc)?;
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
        let colors = [attachment(pass.color.unwrap_or(pass.depth))];
        let depth = attachment(pass.depth);
        let (area, viewport) = whole(pass.size);
        let info = vk::RenderingInfo::default()
            .render_area(area)
            .layer_count(1)
            .color_attachments(&colors[..usize::from(pass.color.is_some())])
            .depth_attachment(&depth);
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

    pub fn raster_tiles<P: Pod>(&mut self, pass: &Tiles, tiles: impl Iterator<Item = Tile<P>>) -> Result<()> {
        let gpu = &*self.gpu;
        let mesh = gpu.context.mesh.as_ref().ok_or_else(missing)?;
        let arguments = gpu.buffer(pass.arguments)?.raw;
        let depth = vk::RenderingAttachmentInfo::default()
            .image_view(gpu.images[pass.depth.0 as usize].view)
            .image_layout(vk::ImageLayout::GENERAL)
            .load_op(vk::AttachmentLoadOp::LOAD)
            .store_op(vk::AttachmentStoreOp::STORE);
        let info = vk::RenderingInfo::default()
            .render_area(whole(pass.size).0)
            .layer_count(1)
            .depth_attachment(&depth);
        let empty = [vk::ClearAttachment {
            aspect_mask: vk::ImageAspectFlags::DEPTH,
            ..vk::ClearAttachment::default()
        }];
        self.timed(pass.name, |device, raw| unsafe {
            device.cmd_begin_rendering(raw, &info);
            for tile in tiles {
                let (rect, viewport) = part(tile.area);
                let cleared = vk::ClearRect {
                    rect,
                    base_array_layer: 0,
                    layer_count: 1,
                };
                device.cmd_set_viewport(raw, 0, &viewport);
                device.cmd_set_scissor(raw, 0, &[rect]);
                device.cmd_clear_attachments(raw, &empty, &[cleared]);
                let stages = gpu.context.shader_stages();
                device.cmd_push_constants(raw, gpu.layout, stages, 0, bytemuck::bytes_of(&tile.push));
                for draw in tile.draws {
                    let pipeline = gpu.pipelines[draw.pipeline.0 as usize];
                    device.cmd_bind_pipeline(raw, vk::PipelineBindPoint::GRAPHICS, pipeline);
                    mesh.cmd_draw_mesh_tasks_indirect(raw, arguments, draw.arguments_offset, 1, 12);
                }
            }
            device.cmd_end_rendering(raw);
        });
        Ok(())
    }

    pub fn draw(&mut self, pass: &Drawing<'_>) {
        let gpu = &*self.gpu;
        let (area, viewport) = whole(pass.size);
        let colors = [vk::RenderingAttachmentInfo::default()
            .image_view(gpu.images[pass.color.0 as usize].view)
            .image_layout(vk::ImageLayout::GENERAL)
            .load_op(if pass.clear {
                vk::AttachmentLoadOp::CLEAR
            } else {
                vk::AttachmentLoadOp::LOAD
            })
            .store_op(vk::AttachmentStoreOp::STORE)];
        let info = vk::RenderingInfo::default()
            .render_area(area)
            .layer_count(1)
            .color_attachments(&colors);
        self.timed(pass.name, |device, raw| unsafe {
            device.cmd_begin_rendering(raw, &info);
            device.cmd_set_viewport(raw, 0, &viewport);
            device.cmd_set_scissor(raw, 0, &[area]);
            device.cmd_push_constants(raw, gpu.layout, gpu.context.shader_stages(), 0, pass.push);
            let pipeline = gpu.pipelines[pass.pipeline.0 as usize];
            device.cmd_bind_pipeline(raw, vk::PipelineBindPoint::GRAPHICS, pipeline);
            device.cmd_draw(raw, pass.vertices, pass.instances, 0, 0);
            device.cmd_end_rendering(raw);
        });
    }
}
