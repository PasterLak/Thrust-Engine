use crate::metal::archive::{Shelf, describe};
use crate::metal::device::Gpu;
use crate::metal::raster::Drawing;
use crate::metal::{RawDevice, failed, missing};
use crate::types::PipelineId;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{
    MTLCompileOptions, MTLComputePipelineState, MTLDataType, MTLDevice, MTLFunction,
    MTLFunctionConstantValues, MTLLibrary, MTLMathMode, MTLPipelineOption, MTLSize,
};
use std::ptr::NonNull;
use thrust_core::{Error, Result, bytemuck, parallel};

const HEADER_WORDS: usize = 4;

#[derive(Clone)]
pub(crate) struct Computing {
    pub raw: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    pub group: MTLSize,
}

#[derive(Clone)]
pub(crate) enum Pipeline {
    Computing(Computing),
    Drawing(Drawing),
}

impl Pipeline {
    pub fn computing(&self) -> Result<&Computing> {
        match self {
            Self::Computing(pipeline) => Ok(pipeline),
            Self::Drawing(_) => Err(Error::new("gpu.pipeline", "the pipeline does not compute")),
        }
    }
}

pub(crate) type RawFunction = Retained<ProtocolObject<dyn MTLFunction>>;

pub(crate) struct Compiled {
    pub pipeline: Computing,
    fresh: Option<RawFunction>,
}

fn unpack(code: &[u32]) -> Option<(MTLSize, &str)> {
    let (header, words) = code.split_first_chunk::<HEADER_WORDS>()?;
    let [width, height, depth, bytes] = header.map(|word| word as usize);
    let text = bytemuck::cast_slice::<u32, u8>(words).get(..bytes)?;
    let group = MTLSize { width, height, depth };
    Some((group, std::str::from_utf8(text).ok()?))
}

pub(crate) fn read(code: &[u32]) -> Result<(MTLSize, &str)> {
    unpack(code).ok_or_else(|| Error::new("gpu.shader", "the shader was not made for Metal"))
}

pub(crate) fn constant_values(constants: &[u32]) -> Retained<MTLFunctionConstantValues> {
    let values = MTLFunctionConstantValues::new();
    for (index, constant) in constants.iter().enumerate() {
        let value = *constant != 0;
        unsafe {
            values.setConstantValue_type_atIndex(NonNull::from(&value).cast(), MTLDataType::Bool, index);
        }
    }
    values
}

pub(crate) fn function(
    device: &RawDevice,
    text: &str,
    values: &MTLFunctionConstantValues,
) -> Result<RawFunction> {
    let options = MTLCompileOptions::new();
    options.setMathMode(MTLMathMode::Relaxed);
    let library = device
        .newLibraryWithSource_options_error(&NSString::from_str(text), Some(&options))
        .map_err(failed("compile shader"))?;
    let name = library
        .functionNames()
        .firstObject()
        .ok_or_else(missing("a shader without functions"))?;
    library
        .newFunctionWithName_constantValues_error(&name, values)
        .map_err(failed("specialize shader"))
}

pub(crate) fn compile(
    device: &RawDevice,
    text: &str,
    group: MTLSize,
    constants: &[u32],
    shelf: &Shelf<'_>,
) -> Result<Compiled> {
    let function = function(device, text, &constant_values(constants))?;
    let info = describe(&function, shelf.archive());
    let create =
        |options| device.newComputePipelineStateWithDescriptor_options_reflection_error(&info, options, None);
    let kept = shelf
        .archive()
        .and_then(|_| create(MTLPipelineOption::FailOnBinaryArchiveMiss).ok());
    let fresh = kept.is_none().then(|| function.clone());
    let raw = kept
        .map_or_else(|| create(MTLPipelineOption::empty()), Ok)
        .map_err(failed("create pipeline"))?;
    let (needed, most) = (
        group.width * group.height * group.depth,
        raw.maxTotalThreadsPerThreadgroup(),
    );
    if needed > most {
        let text = format!("a group of {needed} threads, the GPU allows {most}");
        return Err(Error::new("gpu.group_size", text));
    }
    Ok(Compiled {
        pipeline: Computing { raw, group },
        fresh,
    })
}

impl Gpu {
    fn compile_pipelines(&mut self, shaders: &[Vec<u32>], constants: &[u32]) -> Result<Vec<Pipeline>> {
        let (device, shelf) = (&self.device, self.shelf());
        let progress = &*self.progress;
        progress.expect(shaders.len());
        let compiled = parallel::map(shaders, |code| {
            let (group, text) = read(code)?;
            let made = compile(device, text, group, constants, &shelf);
            progress.finish_one();
            made
        })?;
        let mut pipelines = Vec::with_capacity(compiled.len());
        for made in compiled {
            pipelines.push(Pipeline::Computing(made.pipeline));
            if let Some(archive) = &mut self.archive {
                archive.fresh.extend(made.fresh);
            }
        }
        Ok(pipelines)
    }

    pub fn create_pipelines(&mut self, shaders: &[Vec<u32>], constants: &[u32]) -> Result<Vec<PipelineId>> {
        let created = self.compile_pipelines(shaders, constants)?;
        let first = self.pipelines.len() as u32;
        self.pipelines.extend(created);
        Ok((first..self.pipelines.len() as u32).map(PipelineId).collect())
    }

    pub fn replace_pipelines(
        &mut self,
        ids: &[PipelineId],
        shaders: &[Vec<u32>],
        constants: &[u32],
    ) -> Result<()> {
        let created = self.compile_pipelines(shaders, constants)?;
        self.wait_idle()?;
        for (id, new) in ids.iter().zip(created) {
            self.pipelines[id.0 as usize] = new;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shader_carries_its_group_size() {
        let mut code = vec![8, 4, 1, 5];
        code.extend(bytemuck::pod_collect_to_vec::<u8, u32>(b"hello\0\0\0"));
        let (group, text) = read(&code).unwrap();
        assert_eq!([group.width, group.height, group.depth], [8, 4, 1]);
        assert_eq!(text, "hello");
        code[3] = 9;
        assert!(read(&code).is_err());
        assert!(read(&code[..2]).is_err());
    }
}
