use crate::device::{Gpu, PipelineId};
use crate::failed;
use crate::pipeline_cache::KeptPipelines;
use crate::progress::PipelineProgress;
use ash::vk;
use std::cmp::Reverse;
use std::sync::Arc;
use std::thread::{Builder, JoinHandle};
use thrust_core::{Error, Result, bytemuck, parallel};

#[derive(Clone)]
struct Compiler {
    device: ash::Device,
    layout: vk::PipelineLayout,
    kept: Arc<KeptPipelines>,
    progress: Arc<PipelineProgress>,
}

struct Job {
    first: usize,
    count: usize,
    work: JoinHandle<Result<Vec<vk::Pipeline>>>,
}

#[derive(Default)]
pub(crate) struct PipelineWork {
    jobs: Vec<Job>,
}

impl PipelineWork {
    pub fn destroy(&mut self, device: &ash::Device) {
        for job in self.jobs.drain(..) {
            for pipeline in job.work.join().into_iter().flatten().flatten() {
                unsafe { device.destroy_pipeline(pipeline, None) };
            }
        }
    }
}

pub(crate) fn constant_entries(count: usize) -> Vec<vk::SpecializationMapEntry> {
    let entry = |id| vk::SpecializationMapEntry {
        constant_id: id,
        offset: id * 4,
        size: 4,
    };
    (0..count as u32).map(entry).collect()
}

pub(crate) fn shader_module(device: &ash::Device, code: &[u32]) -> Result<vk::ShaderModule> {
    let info = vk::ShaderModuleCreateInfo::default().code(code);
    unsafe { device.create_shader_module(&info, None) }.map_err(failed("create shader"))
}

impl Compiler {
    fn compile(&self, code: &[u32], constants: &[u32]) -> Result<vk::Pipeline> {
        let entries = constant_entries(constants.len());
        let special = vk::SpecializationInfo::default()
            .map_entries(&entries)
            .data(bytemuck::cast_slice(constants));
        let module = shader_module(&self.device, code)?;
        let stage = vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::COMPUTE)
            .module(module)
            .name(c"main")
            .specialization_info(&special);
        let mut feedback = vk::PipelineCreationFeedback::default();
        let mut report =
            vk::PipelineCreationFeedbackCreateInfo::default().pipeline_creation_feedback(&mut feedback);
        let info = [vk::ComputePipelineCreateInfo::default()
            .stage(stage)
            .layout(self.layout)
            .push_next(&mut report)];
        let result = unsafe { self.device.create_compute_pipelines(self.kept.raw, &info, None) };
        unsafe { self.device.destroy_shader_module(module, None) };
        self.progress.note(feedback);
        self.progress.finish_one();
        self.kept.save_now_and_then();
        Ok(result.map_err(|(_, error)| failed("create pipeline")(error))?[0])
    }
}

fn compile_all(compiler: &Compiler, shaders: &[Vec<u32>], constants: &[u32]) -> Result<Vec<vk::Pipeline>> {
    let mut order: Vec<usize> = (0..shaders.len()).collect();
    order.sort_by_key(|index| Reverse(shaders[*index].len()));
    let made = parallel::map(&order, |index| compiler.compile(&shaders[*index], constants))?;
    let mut created = vec![vk::Pipeline::null(); shaders.len()];
    for (index, pipeline) in order.into_iter().zip(made) {
        created[index] = pipeline;
    }
    Ok(created)
}

impl Gpu {
    fn compiler(&self, count: usize) -> Compiler {
        self.progress.expect(count);
        Compiler {
            device: self.context.device.clone(),
            layout: self.layout,
            kept: Arc::clone(&self.kept),
            progress: Arc::clone(&self.progress),
        }
    }

    pub fn create_pipelines(&mut self, shaders: &[Vec<u32>], constants: &[u32]) -> Result<Vec<PipelineId>> {
        let compiler = self.compiler(shaders.len());
        let created = compile_all(&compiler, shaders, constants)?;
        let first = self.pipelines.len() as u32;
        self.pipelines.extend(created);
        Ok((first..self.pipelines.len() as u32).map(PipelineId).collect())
    }

    pub fn start_pipelines(
        &mut self,
        shaders: Vec<Vec<u32>>,
        constants: Vec<u32>,
    ) -> Result<Vec<PipelineId>> {
        let (first, count, compiler) = (self.pipelines.len(), shaders.len(), self.compiler(shaders.len()));
        let work = move || compile_all(&compiler, &shaders, &constants);
        let work = Builder::new()
            .name("pipelines".into())
            .spawn(work)
            .map_err(Error::wrap("gpu.pipelines", "compiler thread"))?;
        self.work.jobs.push(Job { first, count, work });
        self.pipelines.resize(first + count, vk::Pipeline::null());
        Ok((first..first + count).map(|id| PipelineId(id as u32)).collect())
    }

    pub fn pipelines_ready(&mut self) -> Result<bool> {
        if self.work.jobs.iter().any(|job| !job.work.is_finished()) {
            return Ok(false);
        }
        self.finish_pipelines().map(|()| true)
    }

    pub fn finish_pipelines(&mut self) -> Result<()> {
        if self.work.jobs.is_empty() {
            return Ok(());
        }
        for job in std::mem::take(&mut self.work.jobs) {
            let stopped = |_| Error::new("gpu.pipelines", "the compiler thread stopped");
            let created = job.work.join().map_err(stopped)??;
            self.pipelines[job.first..job.first + job.count].copy_from_slice(&created);
        }
        self.keep_pipelines()
    }

    pub fn replace_pipelines(
        &mut self,
        ids: &[PipelineId],
        shaders: &[Vec<u32>],
        constants: &[u32],
    ) -> Result<()> {
        let compiler = self.compiler(shaders.len());
        let created = compile_all(&compiler, shaders, constants)?;
        self.swap_pipelines(ids, &created)
    }

    pub(crate) fn swap_pipelines(&mut self, ids: &[PipelineId], created: &[vk::Pipeline]) -> Result<()> {
        self.wait_idle()?;
        for (id, new) in ids.iter().zip(created) {
            let old = std::mem::replace(&mut self.pipelines[id.0 as usize], *new);
            unsafe { self.context.device.destroy_pipeline(old, None) };
        }
        Ok(())
    }
}
