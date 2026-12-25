use crate::device::{Gpu, PipelineId};
use crate::failed;
use ash::vk;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread::{Builder, JoinHandle};
use thrust_core::{Error, Fnv, Result, bytemuck, parallel};

const CHECK_BYTES: usize = 8;

#[derive(Clone)]
struct Compiler {
    device: ash::Device,
    layout: vk::PipelineLayout,
    cache: vk::PipelineCache,
}

struct Job {
    first: usize,
    count: usize,
    work: JoinHandle<Result<Vec<vk::Pipeline>>>,
}

struct Store {
    path: PathBuf,
    bytes: usize,
}

#[derive(Default)]
pub(crate) struct PipelineWork {
    pub cache: vk::PipelineCache,
    jobs: Vec<Job>,
    store: Option<Store>,
}

impl PipelineWork {
    pub fn destroy(&mut self, device: &ash::Device) {
        for job in self.jobs.drain(..) {
            for pipeline in job.work.join().into_iter().flatten().flatten() {
                unsafe { device.destroy_pipeline(pipeline, None) };
            }
        }
        unsafe { device.destroy_pipeline_cache(self.cache, None) };
    }
}

fn check(data: &[u8]) -> [u8; CHECK_BYTES] {
    Fnv::default().write(data).finish().to_le_bytes()
}

fn sealed(data: &[u8]) -> Vec<u8> {
    [&check(data)[..], data].concat()
}

fn opened(bytes: &[u8]) -> &[u8] {
    match bytes.split_first_chunk::<CHECK_BYTES>() {
        Some((seal, data)) if *seal == check(data) => data,
        _ => &[],
    }
}

impl Compiler {
    fn compile(&self, code: &[u32], constants: &[u32]) -> Result<vk::Pipeline> {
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
        let info = vk::ShaderModuleCreateInfo::default().code(code);
        let module =
            unsafe { self.device.create_shader_module(&info, None) }.map_err(failed("create shader"))?;
        let stage = vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::COMPUTE)
            .module(module)
            .name(c"main")
            .specialization_info(&special);
        let info = [vk::ComputePipelineCreateInfo::default()
            .stage(stage)
            .layout(self.layout)];
        let result = unsafe { self.device.create_compute_pipelines(self.cache, &info, None) };
        unsafe { self.device.destroy_shader_module(module, None) };
        Ok(result.map_err(|(_, error)| failed("create pipeline")(error))?[0])
    }
}

impl Gpu {
    fn compiler(&self) -> Compiler {
        Compiler {
            device: self.context.device.clone(),
            layout: self.layout,
            cache: self.work.cache,
        }
    }

    pub fn keep_pipelines(&mut self, path: &Path) -> Result<()> {
        let bytes = fs::read(path).unwrap_or_default();
        let data = opened(&bytes);
        let info = vk::PipelineCacheCreateInfo::default().initial_data(data);
        let device = &self.context.device;
        let cache =
            unsafe { device.create_pipeline_cache(&info, None) }.map_err(failed("create pipeline cache"))?;
        let old = std::mem::replace(&mut self.work.cache, cache);
        unsafe { device.destroy_pipeline_cache(old, None) };
        self.work.store = Some(Store {
            path: path.to_owned(),
            bytes: data.len(),
        });
        Ok(())
    }

    fn save_pipelines(&mut self) -> Result<()> {
        let Some(store) = &mut self.work.store else {
            return Ok(());
        };
        let data = unsafe { self.context.device.get_pipeline_cache_data(self.work.cache) }
            .map_err(failed("read pipeline cache"))?;
        if data.len() == store.bytes {
            return Ok(());
        }
        let partial = store
            .path
            .with_extension(format!("{}.partial", std::process::id()));
        fs::write(&partial, sealed(&data))
            .and_then(|()| fs::rename(&partial, &store.path))
            .map_err(Error::wrap("gpu.pipeline_cache", store.path.display()))?;
        store.bytes = data.len();
        Ok(())
    }

    pub fn create_pipelines(&mut self, shaders: &[Vec<u32>], constants: &[u32]) -> Result<Vec<PipelineId>> {
        let compiler = self.compiler();
        let created = parallel::map(shaders, |code| compiler.compile(code, constants))?;
        let first = self.pipelines.len() as u32;
        self.pipelines.extend(created);
        self.save_pipelines()?;
        Ok((first..self.pipelines.len() as u32).map(PipelineId).collect())
    }

    pub fn start_pipelines(
        &mut self,
        shaders: Vec<Vec<u32>>,
        constants: Vec<u32>,
    ) -> Result<Vec<PipelineId>> {
        let (first, count, compiler) = (self.pipelines.len(), shaders.len(), self.compiler());
        let work = move || parallel::map(&shaders, |code| compiler.compile(code, &constants));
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
        self.save_pipelines()
    }

    pub fn replace_pipelines(
        &mut self,
        ids: &[PipelineId],
        shaders: &[Vec<u32>],
        constants: &[u32],
    ) -> Result<()> {
        let compiler = self.compiler();
        let created = parallel::map(shaders, |code| compiler.compile(code, constants))?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_cache_file_is_ignored() {
        let mut bytes = sealed(&[1, 2, 3]);
        assert_eq!(opened(&bytes), [1, 2, 3]);
        bytes[9] ^= 1;
        assert!(opened(&bytes).is_empty());
        assert!(opened(&[1, 2]).is_empty());
        assert!(opened(&[]).is_empty());
    }
}
