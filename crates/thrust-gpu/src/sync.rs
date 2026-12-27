use crate::commands::Commands;
use crate::resources::ImageId;
use ash::vk;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Usage {
    Compute,
    Shade,
    Target,
    Build,
    Transfer,
    Indirect,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct UsageSet(u8);

impl Usage {
    pub const ALL: [Self; 6] = [
        Self::Compute,
        Self::Shade,
        Self::Target,
        Self::Build,
        Self::Transfer,
        Self::Indirect,
    ];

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
    pub const NONE: Self = Self(0);

    pub fn of(usage: Usage) -> Self {
        Self(1 << usage as u8)
    }

    #[must_use]
    pub fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub fn holds(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn iter(self) -> impl Iterator<Item = Usage> {
        Usage::ALL
            .into_iter()
            .filter(move |usage| self.holds(Self::of(*usage)))
    }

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
        let known = |usages: UsageSet| {
            let without = UsageSet(usages.0 & !UsageSet::of(Usage::Build).0);
            if self.gpu.context.rays { usages } else { without }
        };
        let (before, after) = (known(before), known(after));
        let unknown = if self.gpu.context.rays {
            vk::AccessFlags2::NONE
        } else {
            vk::AccessFlags2::ACCELERATION_STRUCTURE_READ_KHR
        };
        let absent = if self.gpu.context.mesh.is_some() {
            vk::PipelineStageFlags2::NONE
        } else {
            vk::PipelineStageFlags2::MESH_SHADER_EXT
        };
        let stages = |usages: UsageSet| {
            let stages = usages.stages() & !absent;
            let computes = stages.contains(vk::PipelineStageFlags2::COMPUTE_SHADER);
            if computes && self.gpu.context.launch.is_some() {
                stages | vk::PipelineStageFlags2::RAY_TRACING_SHADER_KHR
            } else {
                stages
            }
        };
        let (from, to) = (stages(before), stages(after));
        let written = before.writes();
        let accesses = after.accesses() & !unknown;
        let memory = [vk::MemoryBarrier2::default()
            .src_stage_mask(from)
            .src_access_mask(written)
            .dst_stage_mask(to)
            .dst_access_mask(accesses)];
        let mut first = true;
        loop {
            let mut images = [vk::ImageMemoryBarrier2::default(); FRESH_BATCH];
            let mut count = 0;
            for (place, id) in images.iter_mut().zip(fresh.by_ref()) {
                let image = &self.gpu.images[id.0 as usize];
                *place = vk::ImageMemoryBarrier2::default()
                    .src_stage_mask(from)
                    .src_access_mask(written)
                    .dst_stage_mask(to)
                    .dst_access_mask(accesses)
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
