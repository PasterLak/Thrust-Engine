use super::panes::MAX_PANES;
use super::passes::{Declaring, image, images};
use super::pipelines::keep_pipelines;
use super::record::Work;
use super::shaders::screen_effect;
use super::{FRAME_COPIES, Renderer};
use crate::frame::{FrameData, PushData};
use thrust_asset::AssetStore;
use thrust_core::bytemuck::{self, Pod, Zeroable};
use thrust_core::{Error, Result};
use thrust_gpu::{BufferId, BufferKind, Gpu, ImageId, PipelineId, Usage};
use thrust_scene::{EffectStage, MOST_SCREEN_EFFECTS, ScreenEffect};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct EffectRecord {
    values: [f32; 8],
    source: u32,
    target: u32,
    size: [u32; 2],
}

const RECORD_BYTES: u64 = size_of::<EffectRecord>() as u64;
const PANE_BYTES: u64 = MOST_SCREEN_EFFECTS as u64 * RECORD_BYTES;

struct Effect {
    pipeline: PipelineId,
    stage: EffectStage,
    values: Option<[f32; 8]>,
}

#[derive(Clone, Copy)]
struct Step {
    pipeline: PipelineId,
    source: ImageId,
    target: ImageId,
}

#[derive(Default)]
pub(super) struct ScreenEffects {
    list: Vec<Effect>,
    records: Option<BufferId>,
    address: u64,
}

struct Chain<'a> {
    effects: &'a ScreenEffects,
    spare: [ImageId; 2],
    pane: bool,
}

impl Chain<'_> {
    fn active(&self, stage: EffectStage) -> impl Iterator<Item = (PipelineId, [f32; 8])> {
        let listed = self
            .effects
            .list
            .iter()
            .filter(move |effect| effect.stage == stage && !(self.pane && stage == EffectStage::Light));
        listed.filter_map(|effect| Some((effect.pipeline, effect.values?)))
    }

    fn other(&self, picture: ImageId) -> ImageId {
        self.spare[usize::from(picture == self.spare[0])]
    }

    fn light(&self, seen: ImageId) -> impl Iterator<Item = (Step, [f32; 8])> {
        let mut source = seen;
        self.active(EffectStage::Light).map(move |(pipeline, values)| {
            let target = self.other(source);
            let step = Step {
                pipeline,
                source: std::mem::replace(&mut source, target),
                target,
            };
            (step, values)
        })
    }

    fn lit(&self, seen: ImageId) -> ImageId {
        self.light(seen).last().map_or(seen, |(step, _)| step.target)
    }

    fn painted(&self, lit: ImageId, screen: ImageId) -> ImageId {
        match self.active(EffectStage::Picture).next() {
            Some(_) => self.other(lit),
            None => screen,
        }
    }

    fn picture(&self, painted: ImageId, screen: ImageId) -> impl Iterator<Item = (Step, [f32; 8])> {
        let mut source = painted;
        let last = self.active(EffectStage::Picture).count().saturating_sub(1);
        let active = self.active(EffectStage::Picture).enumerate();
        active.map(move |(index, (pipeline, values))| {
            let target = if index == last { screen } else { self.other(source) };
            let step = Step {
                pipeline,
                source: std::mem::replace(&mut source, target),
                target,
            };
            (step, values)
        })
    }
}

impl Renderer {
    pub fn add_effect(&mut self, gpu: &mut Gpu, store: &AssetStore, effect: &ScreenEffect) -> Result<usize> {
        let index = self.effects.list.len();
        if index == MOST_SCREEN_EFFECTS {
            return Err(Error::new("render.limit", "too many screen effects"));
        }
        let code = screen_effect(store, effect)?;
        if self.effects.records.is_none() {
            let size = (FRAME_COPIES * MAX_PANES) as u64 * PANE_BYTES;
            self.effects.records = Some(gpu.create_buffer(size, BufferKind::Shared)?);
        }
        let made = gpu.create_pipelines(&[code], &self.pipelines.constants())?;
        keep_pipelines(gpu);
        let missing = || Error::new("render.pipeline", "a screen effect was not compiled");
        self.effects.list.push(Effect {
            pipeline: made.first().copied().ok_or_else(missing)?,
            stage: effect.stage,
            values: None,
        });
        Ok(index)
    }

    pub fn set_effect(&mut self, effect: usize, values: Option<[f32; 8]>) -> Result<()> {
        let unknown = || Error::new("render.unknown", "unknown screen effect");
        self.effects.list.get_mut(effect).ok_or_else(unknown)?.values = values;
        Ok(())
    }

    fn chain(&self) -> Chain<'_> {
        Chain {
            effects: &self.effects,
            spare: self.targets.frame.effects,
            pane: self.composed,
        }
    }

    pub(super) fn write_screen_effects(
        &mut self,
        gpu: &mut Gpu,
        data: &mut FrameData,
        seen: ImageId,
    ) -> Result<()> {
        let Some(buffer) = self.effects.records else {
            return Ok(());
        };
        let mut records = [EffectRecord::zeroed(); MOST_SCREEN_EFFECTS];
        let chain = self.chain();
        let (lit, screen) = (chain.lit(seen), self.screen());
        let steps = chain
            .light(seen)
            .chain(chain.picture(chain.painted(lit, screen), screen));
        for (record, (step, values)) in records.iter_mut().zip(steps) {
            *record = EffectRecord {
                values,
                source: step.source.slot(),
                target: step.target.slot(),
                size: self.output,
            };
        }
        data.picture = lit.slot();
        let start = gpu.frame_slot() as u64 * MAX_PANES as u64 * PANE_BYTES;
        gpu.write(
            buffer,
            start + u64::from(data.pane) * PANE_BYTES,
            bytemuck::cast_slice(&records),
        )?;
        self.effects.address = gpu.address(buffer)? + start;
        Ok(())
    }

    pub(super) fn declare_light_effects(
        &self,
        declaring: &mut Declaring<'_>,
        data: &FrameData,
        frame: u64,
        seen: ImageId,
    ) -> [ImageId; 2] {
        let chain = self.chain();
        let lit = chain.lit(seen);
        for (index, (step, _)) in chain.light(seen).enumerate() {
            self.declare_step(declaring, data, frame, (index, step));
        }
        [lit, chain.painted(lit, self.screen())]
    }

    pub(super) fn declare_picture_effects(
        &self,
        declaring: &mut Declaring<'_>,
        data: &FrameData,
        frame: u64,
        painted: ImageId,
    ) {
        let chain = self.chain();
        let before = chain.active(EffectStage::Light).count();
        for (index, (step, _)) in chain.picture(painted, self.screen()).enumerate() {
            self.declare_step(declaring, data, frame, (before + index, step));
        }
    }

    fn declare_step(
        &self,
        declaring: &mut Declaring<'_>,
        data: &FrameData,
        frame: u64,
        (index, step): (usize, Step),
    ) {
        let record = self.effects.address + u64::from(data.pane) * PANE_BYTES + index as u64 * RECORD_BYTES;
        let push = PushData {
            frame,
            source: record as u32,
            target: (record >> 32) as u32,
            ..PushData::zeroed()
        };
        let now = self.history().0;
        let targets = &self.targets;
        let work = Work::Effect {
            push,
            pipeline: step.pipeline,
            groups: self.output.map(|side| side.div_ceil(8)),
        };
        declaring
            .graph
            .pass("effects", work)
            .reads(
                Usage::Compute,
                &images([step.source, targets.depth[now], targets.normals[now]]),
            )
            .writes(Usage::Compute, &[image(step.target)]);
    }
}
