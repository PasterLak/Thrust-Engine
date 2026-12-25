use super::Renderer;
use super::passes::{Declaring, image};
use super::shaders::Shader;
use crate::frame::PushData;
use crate::smoke::{SmokeDesc, SmokeSource};
use thrust_core::{Error, Result};
use thrust_gpu::{Gpu, ImageId, Resource, Usage};

const MOVE: u32 = 0;
const MEASURE: u32 = 1;
const PRESS: u32 = 2;
const CORRECT: u32 = 3;
const SHINE: u32 = 4;
const SWEEPS: u32 = 14;

impl Renderer {
    pub fn add_smoke(&mut self, gpu: &mut Gpu, desc: &SmokeDesc) -> Result<usize> {
        if self.studio.is_some() || self.rooms.is_some() || !self.casts_rays() {
            return Err(Error::new(
                "render.smoke",
                "smoke boxes need the ray traced renderer of worlds",
            ));
        }
        self.pipelines.ensure(gpu, Shader::Smoke)?;
        self.pipelines.ensure(gpu, Shader::SmokeSolid)?;
        self.volumes.smokes.add(gpu, desc)
    }

    pub fn feed_smoke(&mut self, smoke: usize, sources: &[SmokeSource]) -> Result<()> {
        self.volumes.smokes.feed(smoke, sources)
    }

    pub fn remove_smoke(&mut self, gpu: &mut Gpu, smoke: usize) -> Result<()> {
        self.graph.forget();
        self.volumes.smokes.remove(gpu, smoke)
    }

    pub(super) fn smoke_picture(&self, index: usize) -> ImageId {
        let used = self.volumes.smokes.used(index);
        used.map_or(self.targets.shelter, |(atlas, _)| atlas)
    }

    pub(super) fn declare_smoke(&self, declaring: &mut Declaring<'_>, push: PushData) {
        let smokes = &self.volumes.smokes;
        for index in 0..smokes.count() {
            let Some((atlas, buffers)) = smokes.used(index) else {
                continue;
            };
            let groups = smokes.groups(index);
            let state = buffers.map(Resource::Buffer);
            let push = PushData {
                source: index as u32,
                ..push
            };
            if self.casts_rays() {
                declaring
                    .tracing("smoke", Shader::SmokeSolid, push, groups)
                    .writes(Usage::Compute, &state[6..]);
            }
            let sweeps = (0..SWEEPS * 2).map(|sweep| (PRESS, sweep & 1));
            let stages = [(MOVE, 0), (MEASURE, 0)].into_iter().chain(sweeps);
            for (step_size, target) in stages.chain([(CORRECT, 0), (SHINE, 0)]) {
                let push = PushData {
                    step_size,
                    target,
                    ..push
                };
                let pass = declaring
                    .compute("smoke", Shader::Smoke, push, groups)
                    .writes(Usage::Compute, &state);
                if step_size == SHINE {
                    pass.writes(Usage::Compute, &[image(atlas)]);
                }
            }
        }
    }
}
