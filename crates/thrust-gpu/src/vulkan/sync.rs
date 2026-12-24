use crate::types::{ImageId, Usage, UsageSet};
use crate::vulkan::commands::Commands;
use ash::vk;

impl Usage {
    fn stages(self) -> vk::PipelineStageFlags2 {
        type Stage = vk::PipelineStageFlags2;
        match self {
            Self::Compute => Stage::COMPUTE_SHADER,
            Self::Shade => Stage::MESH_SHADER_EXT | Stage::FRAGMENT_SHADER,
            Self::Target => {
                Stage::COLOR_ATTACHMENT_OUTPUT | Stage::EARLY_FRAGMENT_TESTS | Stage::LATE_FRAGMENT_TESTS
            }
            Self::Build => Stage::ACCELERATION_STRUCTURE_BUILD_KHR,
            Self::Transfer => Stage::ALL_TRANSFER,
            Self::Indirect => Stage::DRAW_INDIRECT,
        }
    }

    fn reads(self) -> vk::AccessFlags2 {
        type Access = vk::AccessFlags2;
        match self {
            Self::Compute => Access::SHADER_READ | Access::ACCELERATION_STRUCTURE_READ_KHR,
            Self::Shade => Access::SHADER_READ,
            Self::Target => Access::COLOR_ATTACHMENT_READ | Access::DEPTH_STENCIL_ATTACHMENT_READ,
            Self::Build => Access::ACCELERATION_STRUCTURE_READ_KHR | Access::SHADER_READ,
            Self::Transfer => Access::TRANSFER_READ,
            Self::Indirect => Access::INDIRECT_COMMAND_READ,
        }
    }

    fn writes(self) -> vk::AccessFlags2 {
        type Access = vk::AccessFlags2;
        match self {
            Self::Compute => Access::SHADER_WRITE,
            Self::Target => Access::COLOR_ATTACHMENT_WRITE | Access::DEPTH_STENCIL_ATTACHMENT_WRITE,
            Self::Build => Access::ACCELERATION_STRUCTURE_WRITE_KHR,
            Self::Transfer => Access::TRANSFER_WRITE,
            Self::Shade | Self::Indirect => Access::NONE,
        }
    }
}

impl UsageSet {
    fn stages(self) -> vk::PipelineStageFlags2 {
        if self.is_empty() {
            return vk::PipelineStageFlags2::ALL_COMMANDS;
        }
        self.iter()
            .fold(vk::PipelineStageFlags2::NONE, |all, usage| all | usage.stages())
    }

    fn writes(self) -> vk::AccessFlags2 {
        self.iter()
            .fold(vk::AccessFlags2::NONE, |all, usage| all | usage.writes())
    }

    fn accesses(self) -> vk::AccessFlags2 {
        self.iter().fold(vk::AccessFlags2::NONE, |all, usage| {
            all | usage.reads() | usage.writes()
        })
    }
}

const FRESH_BATCH: usize = 16;

impl Commands<'_> {
    pub fn synchronize(
        &mut self,
        before: UsageSet,
        after: UsageSet,
        mut fresh: impl Iterator<Item = ImageId>,
    ) {
        let device = &self.gpu.context.device;
        let memory = [vk::MemoryBarrier2::default()
            .src_stage_mask(before.stages())
            .src_access_mask(before.writes())
            .dst_stage_mask(after.stages())
            .dst_access_mask(after.accesses())];
        let mut first = true;
        loop {
            let mut images = [vk::ImageMemoryBarrier2::default(); FRESH_BATCH];
            let mut count = 0;
            for (place, id) in images.iter_mut().zip(fresh.by_ref()) {
                let image = &self.gpu.images[id.0 as usize];
                *place = vk::ImageMemoryBarrier2::default()
                    .src_stage_mask(before.stages())
                    .src_access_mask(before.writes())
                    .dst_stage_mask(after.stages())
                    .dst_access_mask(after.accesses())
                    .old_layout(vk::ImageLayout::UNDEFINED)
                    .new_layout(vk::ImageLayout::GENERAL)
                    .image(image.raw)
                    .subresource_range(image.whole());
                count += 1;
            }
            if count == 0 && !first {
                return;
            }
            let memory = if first { &memory[..] } else { &[] };
            let info = vk::DependencyInfo::default()
                .memory_barriers(memory)
                .image_memory_barriers(&images[..count]);
            unsafe { device.cmd_pipeline_barrier2(self.raw, &info) };
            if count < FRESH_BATCH {
                return;
            }
            first = false;
        }
    }
}
