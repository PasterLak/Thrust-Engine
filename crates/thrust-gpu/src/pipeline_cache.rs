use crate::device::Gpu;
use crate::failed;
use ash::vk;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use thrust_core::{Error, Fnv, Result};

const SUM_BYTES: usize = 8;
const LARGEST: usize = 64 << 20;
const PAUSE: Duration = Duration::from_secs(3);

fn seal(data: &[u8]) -> Vec<u8> {
    let mut sealed = Fnv::default().write(data).finish().to_le_bytes().to_vec();
    sealed.extend_from_slice(data);
    sealed
}

fn unseal(bytes: &[u8]) -> Option<&[u8]> {
    let (sum, data) = bytes.split_first_chunk::<SUM_BYTES>()?;
    let whole = Fnv::default().write(data).finish() == u64::from_le_bytes(*sum);
    (whole && data.len() <= LARGEST).then_some(data)
}

pub(crate) struct KeptPipelines {
    device: ash::Device,
    pub raw: vk::PipelineCache,
    file: Option<PathBuf>,
    saved: Mutex<(usize, Instant)>,
}

impl KeptPipelines {
    pub fn none(device: &ash::Device) -> Self {
        Self {
            device: device.clone(),
            raw: vk::PipelineCache::null(),
            file: None,
            saved: Mutex::new((0, Instant::now())),
        }
    }

    pub fn save_now_and_then(&self) {
        if let (Some(file), Ok(mut saved)) = (&self.file, self.saved.try_lock())
            && saved.1.elapsed() > PAUSE
        {
            let _ = self.write(file, &mut saved);
        }
    }

    fn save(&self, file: &Path) -> Result<()> {
        let mut saved = self.saved.lock().unwrap_or_else(PoisonError::into_inner);
        self.write(file, &mut saved)
    }

    fn write(&self, file: &Path, saved: &mut (usize, Instant)) -> Result<()> {
        if self.raw == vk::PipelineCache::null() {
            return Ok(());
        }
        let data = unsafe { self.device.get_pipeline_cache_data(self.raw) }
            .map_err(failed("read pipeline cache"))?;
        saved.1 = Instant::now();
        if data.len() == saved.0 {
            return Ok(());
        }
        if data.len() > LARGEST {
            let _ = fs::remove_file(file);
            return Ok(());
        }
        let partial = file.with_extension(format!("{}.partial", std::process::id()));
        let wrap = || Error::wrap("gpu.pipeline_cache", file.display());
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder).map_err(wrap())?;
        }
        fs::write(&partial, seal(&data)).map_err(wrap())?;
        fs::rename(&partial, file).map_err(wrap())?;
        saved.0 = data.len();
        Ok(())
    }
}

impl Gpu {
    pub fn load_pipeline_cache(&mut self, file: &Path) -> Result<()> {
        self.finish_pipelines()?;
        let bytes = fs::read(file).unwrap_or_default();
        let data = unseal(&bytes).unwrap_or_default();
        let info = vk::PipelineCacheCreateInfo::default().initial_data(data);
        let device = &self.context.device;
        let raw =
            unsafe { device.create_pipeline_cache(&info, None) }.map_err(failed("create pipeline cache"))?;
        let kept = Arc::new(KeptPipelines {
            device: device.clone(),
            raw,
            file: Some(file.to_path_buf()),
            saved: Mutex::new((data.len(), Instant::now())),
        });
        let old = std::mem::replace(&mut self.kept, kept);
        unsafe { device.destroy_pipeline_cache(old.raw, None) };
        Ok(())
    }

    pub fn has_pipeline_cache(&self) -> bool {
        self.kept.file.is_some()
    }

    pub fn keep_pipelines(&mut self) -> Result<()> {
        match &self.kept.file {
            Some(file) => self.kept.save(file),
            None => Ok(()),
        }
    }

    pub fn save_pipeline_cache(&mut self, file: &Path) -> Result<()> {
        self.kept.save(file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damaged_or_short_caches_are_ignored() {
        let mut sealed = seal(b"pipelines");
        assert_eq!(unseal(&sealed), Some(&b"pipelines"[..]));
        sealed[10] ^= 1;
        assert_eq!(unseal(&sealed), None);
        assert_eq!(unseal(&sealed[..5]), None);
    }
}
