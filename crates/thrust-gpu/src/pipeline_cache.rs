use crate::device::Gpu;
use crate::failed;
use ash::vk;
use std::fs;
use std::path::Path;
use thrust_core::{Error, Fnv, Result};

const SUM_BYTES: usize = 8;
const LARGEST: usize = 64 << 20;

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

impl Gpu {
    pub fn load_pipeline_cache(&mut self, file: &Path) -> Result<()> {
        self.finish_pipelines()?;
        let bytes = fs::read(file).unwrap_or_default();
        let data = unseal(&bytes).unwrap_or_default();
        let info = vk::PipelineCacheCreateInfo::default().initial_data(data);
        let device = &self.context.device;
        let cache =
            unsafe { device.create_pipeline_cache(&info, None) }.map_err(failed("create pipeline cache"))?;
        let old = std::mem::replace(&mut self.pipeline_cache, cache);
        unsafe { device.destroy_pipeline_cache(old, None) };
        self.saved_cache = data.len();
        self.cache_file = Some(file.to_path_buf());
        Ok(())
    }

    pub fn has_pipeline_cache(&self) -> bool {
        self.cache_file.is_some()
    }

    pub fn keep_pipelines(&mut self) -> Result<()> {
        match self.cache_file.clone() {
            Some(file) => self.save_pipeline_cache(&file),
            None => Ok(()),
        }
    }

    pub fn save_pipeline_cache(&mut self, file: &Path) -> Result<()> {
        if self.pipeline_cache == vk::PipelineCache::null() {
            return Ok(());
        }
        let data = unsafe { self.context.device.get_pipeline_cache_data(self.pipeline_cache) }
            .map_err(failed("read pipeline cache"))?;
        if data.len() == self.saved_cache {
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
        self.saved_cache = data.len();
        Ok(())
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
