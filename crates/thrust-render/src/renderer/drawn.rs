use super::Renderer;
use super::passes::{Declaring, image, images};
use super::record::Work;
use super::shaders::Shader;
use crate::Lines;
use crate::frame::{FrameData, PushData};
use thrust_gpu::{Resource, Usage};

const LINES_PER_GROUP: usize = 64;

pub(super) fn sheet(groups: u32) -> [u32; 2] {
    if groups > 256 {
        [256, groups.div_ceil(256)]
    } else {
        [groups, 1]
    }
}

impl Renderer {
    pub fn lines(&mut self) -> &mut Lines {
        &mut self.lines
    }

    pub(super) fn declare_particles(&self, declaring: &mut Declaring<'_>, data: &FrameData, push: PushData) {
        let Some(scene) = self.scene.as_ref().filter(|_| data.particle_count > 0) else {
            return;
        };
        let (t, now) = (&self.targets, self.history().0);
        let pool = [Resource::Buffer(scene.particles.pool)];
        if data.pane == 0 {
            if scene.particles.spawns().next().is_some() {
                declaring
                    .graph
                    .pass("particle_spawn", Work::SpawnParticles { push })
                    .writes(Usage::Compute, &pool);
            }
            declaring
                .tracing(
                    "particle_step",
                    Shader::ParticleStep,
                    push,
                    [scene.particles.groups(), 1],
                )
                .writes(Usage::Compute, &pool);
        }
        declaring
            .graph
            .pass("particle_draw", Work::DrawParticles { push })
            .reads(Usage::Shade, &pool)
            .reads(Usage::Shade, &images([t.depth[now], t.fog_sum]))
            .reads(Usage::Shade, &[Resource::Buffer(self.exposure)])
            .writes(Usage::Target, &[image(t.frame.hdr)]);
    }

    pub(super) fn declare_lines(&self, declaring: &mut Declaring<'_>, push: PushData) {
        let Some((pipeline, address)) = self.pipelines.lines().zip(self.line_records) else {
            return;
        };
        let count = self.lines.count();
        let work = Work::DrawLines {
            push: PushData {
                source: address as u32,
                target: (address >> 32) as u32,
                step_size: count as u32,
                ..push
            },
            pipeline,
            screen: self.screen(),
            groups: sheet(count.div_ceil(LINES_PER_GROUP) as u32),
        };
        declaring
            .graph
            .pass("lines", work)
            .reads(Usage::Shade, &[image(self.targets.depth[self.history().0])])
            .writes(Usage::Target, &[image(self.screen())]);
    }
}
