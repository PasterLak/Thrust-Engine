use crate::metal::device::Gpu;
use crate::metal::pipeline::RawFunction;
use crate::metal::{RawDevice, failed};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::{NSArray, NSString, NSURL};
use objc2_metal::{MTLBinaryArchive, MTLBinaryArchiveDescriptor, MTLComputePipelineDescriptor, MTLDevice};
use std::fs;
use std::path::{Path, PathBuf};
use thrust_core::{Error, Result};

type RawArchive = Retained<ProtocolObject<dyn MTLBinaryArchive>>;

pub(crate) struct Archive {
    raw: RawArchive,
    file: PathBuf,
    pub fresh: Vec<RawFunction>,
}

fn address(file: &Path) -> Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(&file.to_string_lossy()))
}

fn open(device: &RawDevice, file: &Path) -> Result<RawArchive> {
    let info = MTLBinaryArchiveDescriptor::new();
    if file.is_file() {
        info.setUrl(Some(&address(file)));
        if let Ok(raw) = device.newBinaryArchiveWithDescriptor_error(&info) {
            return Ok(raw);
        }
        info.setUrl(None);
    }
    device
        .newBinaryArchiveWithDescriptor_error(&info)
        .map_err(failed("create pipeline cache"))
}

pub(crate) fn describe(
    function: &RawFunction,
    archive: Option<&ProtocolObject<dyn MTLBinaryArchive>>,
) -> Retained<MTLComputePipelineDescriptor> {
    let info = MTLComputePipelineDescriptor::new();
    info.setComputeFunction(Some(function));
    if let Some(archive) = archive {
        info.setBinaryArchives(Some(&NSArray::from_slice(&[archive])));
    }
    info
}

pub(crate) struct Shelf<'a>(Option<&'a ProtocolObject<dyn MTLBinaryArchive>>);

unsafe impl Send for Shelf<'_> {}
unsafe impl Sync for Shelf<'_> {}

impl<'a> Shelf<'a> {
    pub const EMPTY: Self = Self(None);

    pub fn archive(&self) -> Option<&'a ProtocolObject<dyn MTLBinaryArchive>> {
        self.0
    }
}

impl Gpu {
    pub(crate) fn shelf(&self) -> Shelf<'_> {
        Shelf(self.archive.as_ref().map(|archive| &*archive.raw))
    }

    pub fn load_pipeline_cache(&mut self, file: &Path) -> Result<()> {
        if std::env::var_os("MTL_SHADER_VALIDATION").is_some_and(|value| value != "0") {
            return Ok(());
        }
        self.archive = Some(Archive {
            raw: open(&self.device, file)?,
            file: file.to_path_buf(),
            fresh: Vec::new(),
        });
        Ok(())
    }

    pub fn has_pipeline_cache(&self) -> bool {
        self.archive.is_some()
    }

    pub fn keep_pipelines(&mut self) -> Result<()> {
        match self.archive.as_ref().map(|archive| archive.file.clone()) {
            Some(file) => self.save_pipeline_cache(&file),
            None => Ok(()),
        }
    }

    pub fn save_pipeline_cache(&mut self, file: &Path) -> Result<()> {
        let Some(archive) = &mut self.archive else {
            return Ok(());
        };
        if archive.fresh.is_empty() {
            return Ok(());
        }
        for function in archive.fresh.drain(..) {
            archive
                .raw
                .addComputePipelineFunctionsWithDescriptor_error(&describe(&function, None))
                .map_err(failed("keep pipeline"))?;
        }
        let wrap = || Error::wrap("gpu.pipeline_cache", file.display());
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder).map_err(wrap())?;
        }
        let partial = file.with_extension(format!("{}.partial", std::process::id()));
        archive
            .raw
            .serializeToURL_error(&address(&partial))
            .map_err(failed("save pipeline cache"))?;
        fs::rename(&partial, file).map_err(wrap())
    }
}
