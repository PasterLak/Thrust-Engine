#![allow(unsafe_code)]

use crate::context::{Gpu, SCREEN};
use crate::source::{flock_source, library_source};
use crate::targets::{DEPTH, PICTURE, shadow_format};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::{NSError, NSString};
use objc2_metal::{
    MTLBlendFactor, MTLColorWriteMask, MTLCompareFunction, MTLCompileOptions, MTLDataType,
    MTLDepthStencilDescriptor, MTLDepthStencilState, MTLDevice, MTLFunction, MTLFunctionConstantValues,
    MTLLibrary, MTLPixelFormat, MTLPrimitiveTopologyClass, MTLRenderPipelineDescriptor,
    MTLRenderPipelineState, MTLSamplerAddressMode, MTLSamplerDescriptor, MTLSamplerMinMagFilter,
    MTLSamplerMipFilter, MTLSamplerState,
};
use std::ptr::NonNull;
use thrust_core::{Error, Result};
use thrust_raster::Quality;
use thrust_raster::backend::{Look, Step};

pub(crate) type Pipeline = Retained<ProtocolObject<dyn MTLRenderPipelineState>>;
pub(crate) type DepthState = Retained<ProtocolObject<dyn MTLDepthStencilState>>;
pub(crate) type Sampler = Retained<ProtocolObject<dyn MTLSamplerState>>;
type Library = Retained<ProtocolObject<dyn MTLLibrary>>;
type Function = Retained<ProtocolObject<dyn MTLFunction>>;

pub(crate) struct Shaders {
    library: Library,
    flock: Library,
    pub shadow_depth: DepthState,
    pub solid_depth: DepthState,
    pub behind_depth: DepthState,
}

pub(crate) struct Pipelines {
    early: Vec<Pipeline>,
    solid: Vec<Pipeline>,
    shadow: Vec<Pipeline>,
    water: Pipeline,
    pub speck: Pipeline,
    pub trail: Pipeline,
    pub speck_shadow: Pipeline,
    pub sky: Pipeline,
    pub copy: Pipeline,
    pub sampler: Sampler,
}

#[derive(Clone, Copy)]
struct Plan<'a> {
    vertex: &'a str,
    fragment: Option<&'a str>,
    look: Look,
    color: Option<MTLPixelFormat>,
    depth: Option<MTLPixelFormat>,
    samples: u32,
    blended: bool,
    glowing: bool,
}

pub(crate) fn failed(name: &str) -> impl FnOnce(Retained<NSError>) -> Error {
    move |error| {
        Error::new(
            "metal.shader",
            format!("{name}: {}", error.localizedDescription()),
        )
    }
}

impl Shaders {
    pub fn new(gpu: &Gpu) -> Result<Self> {
        let options = MTLCompileOptions::new();
        options.setPreserveInvariance(true);
        let library = |name: &str, source: String| {
            gpu.newLibraryWithSource_options_error(&NSString::from_str(&source), Some(&options))
                .map_err(failed(name))
        };
        let depth = |compare, write| {
            let descriptor = MTLDepthStencilDescriptor::new();
            descriptor.setDepthCompareFunction(compare);
            descriptor.setDepthWriteEnabled(write);
            gpu.newDepthStencilStateWithDescriptor(&descriptor)
                .ok_or_else(|| Error::new("metal.shader", "no depth state"))
        };
        Ok(Self {
            library: library("library", library_source())?,
            flock: library("flock", flock_source())?,
            shadow_depth: depth(MTLCompareFunction::LessEqual, true)?,
            solid_depth: depth(MTLCompareFunction::GreaterEqual, true)?,
            behind_depth: depth(MTLCompareFunction::GreaterEqual, false)?,
        })
    }

    fn function(&self, name: &str, look: Look, quality: &Quality) -> Result<Function> {
        let values = MTLFunctionConstantValues::new();
        for (index, flag) in [look.skinned, look.cutout, look.bumpy].iter().enumerate() {
            let value = NonNull::from(flag).cast();
            unsafe { values.setConstantValue_type_atIndex(value, MTLDataType::Bool, index) };
        }
        let layered = NonNull::from(&look.layered).cast();
        unsafe { values.setConstantValue_type_atIndex(layered, MTLDataType::Bool, 6) };
        let numbers = [
            quality.shadow_cascades as i32,
            quality.shadow_taps as i32,
            quality.lamp_layers() as i32,
        ];
        for (index, number) in numbers.iter().enumerate() {
            let value = NonNull::from(number).cast();
            unsafe { values.setConstantValue_type_atIndex(value, MTLDataType::Int, index + 3) };
        }
        let library = if name.starts_with("speck_") || name.starts_with("trail_") {
            &self.flock
        } else {
            &self.library
        };
        library
            .newFunctionWithName_constantValues_error(&NSString::from_str(name), &values)
            .map_err(failed(name))
    }

    fn pipeline(&self, gpu: &Gpu, plan: &Plan, quality: &Quality) -> Result<Pipeline> {
        let descriptor = MTLRenderPipelineDescriptor::new();
        let vertex = self.function(plan.vertex, plan.look, quality)?;
        descriptor.setLabel(Some(&NSString::from_str(plan.fragment.unwrap_or(plan.vertex))));
        descriptor.setVertexFunction(Some(&vertex));
        if let Some(name) = plan.fragment {
            let fragment = self.function(name, plan.look, quality)?;
            descriptor.setFragmentFunction(Some(&fragment));
        }
        descriptor.setRasterSampleCount(plan.samples as usize);
        unsafe { descriptor.setInputPrimitiveTopology(MTLPrimitiveTopologyClass::Triangle) };
        if let Some(format) = plan.depth {
            descriptor.setDepthAttachmentPixelFormat(format);
        }
        if let Some(format) = plan.color {
            let color = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(0) };
            color.setPixelFormat(format);
            if plan.vertex == "early_vertex" {
                color.setWriteMask(MTLColorWriteMask::None);
            }
            color.setBlendingEnabled(plan.blended);
            color.setSourceRGBBlendFactor(if plan.glowing {
                MTLBlendFactor::One
            } else {
                MTLBlendFactor::SourceAlpha
            });
            color.setDestinationRGBBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
            color.setSourceAlphaBlendFactor(MTLBlendFactor::One);
            color.setDestinationAlphaBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
        }
        gpu.newRenderPipelineStateWithDescriptor_error(&descriptor)
            .map_err(failed(plan.fragment.unwrap_or(plan.vertex)))
    }
}

impl Pipelines {
    pub fn new(gpu: &Gpu, shaders: &Shaders, quality: &Quality, windowed: bool) -> Result<Self> {
        let lit = Plan {
            vertex: "mesh_vertex",
            fragment: Some("surface_fragment"),
            look: Look::numbered(0),
            color: Some(PICTURE),
            depth: Some(DEPTH),
            samples: quality.samples,
            blended: false,
            glowing: false,
        };
        let build = |plan: Plan| shaders.pipeline(gpu, &plan, quality);
        let holes = |look: Look| look.cutout.then_some("hole_fragment");
        let solid = (0..Look::COUNT)
            .map(Look::numbered)
            .map(|look| build(Plan { look, ..lit }));
        let early = (0..Look::DEPTH_COUNT).step_by(2).map(Look::numbered).map(|look| {
            build(Plan {
                vertex: "early_vertex",
                fragment: None,
                look,
                ..lit
            })
        });
        let shadow = (0..Look::DEPTH_COUNT).map(Look::numbered).map(|look| {
            build(Plan {
                vertex: "shadow_vertex",
                fragment: holes(look),
                look,
                color: None,
                depth: Some(shadow_format(quality)),
                samples: 1,
                blended: false,
                glowing: false,
            })
        });
        let flying = Plan {
            vertex: "speck_vertex",
            fragment: Some("speck_fragment"),
            blended: true,
            glowing: true,
            ..lit
        };
        Ok(Self {
            early: early.collect::<Result<_>>()?,
            solid: solid.collect::<Result<_>>()?,
            shadow: shadow.collect::<Result<_>>()?,
            water: build(Plan {
                fragment: Some("water_fragment"),
                blended: true,
                ..lit
            })?,
            speck: build(flying)?,
            trail: build(Plan {
                vertex: "trail_vertex",
                ..flying
            })?,
            speck_shadow: build(Plan {
                vertex: "speck_shadow_vertex",
                fragment: Some("speck_shadow_fragment"),
                color: None,
                depth: Some(shadow_format(quality)),
                samples: 1,
                blended: false,
                ..flying
            })?,
            sky: build(Plan {
                vertex: "screen_vertex",
                fragment: Some("sky_fragment"),
                ..lit
            })?,
            copy: build(Plan {
                vertex: "screen_vertex",
                fragment: Some("copy_fragment"),
                color: Some(if windowed { SCREEN } else { PICTURE }),
                depth: None,
                samples: 1,
                ..lit
            })?,
            sampler: sampler(gpu, quality)?,
        })
    }

    pub fn of(&self, step: Step, look: Look) -> &Pipeline {
        match step {
            Step::Shadow(_) => &self.shadow[look.index() % Look::DEPTH_COUNT],
            Step::Early => &self.early[usize::from(look.skinned)],
            _ if look.water => &self.water,
            _ => &self.solid[look.index()],
        }
    }
}

fn sampler(gpu: &Gpu, quality: &Quality) -> Result<Sampler> {
    let descriptor = MTLSamplerDescriptor::new();
    descriptor.setMinFilter(MTLSamplerMinMagFilter::Linear);
    descriptor.setMagFilter(MTLSamplerMinMagFilter::Linear);
    descriptor.setMipFilter(MTLSamplerMipFilter::Linear);
    descriptor.setSAddressMode(MTLSamplerAddressMode::Repeat);
    descriptor.setTAddressMode(MTLSamplerAddressMode::Repeat);
    descriptor.setMaxAnisotropy(quality.anisotropy.clamp(1.0, 16.0) as usize);
    gpu.newSamplerStateWithDescriptor(&descriptor)
        .ok_or_else(|| Error::new("metal.shader", "no sampler"))
}
