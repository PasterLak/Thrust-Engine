#![allow(unsafe_code)]

use crate::context::{Gpu, SCREEN};
use crate::targets::{DEPTH, PICTURE, shadow_format};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::{NSError, NSString};
use objc2_metal::{
    MTLBlendFactor, MTLColorWriteMask, MTLCompareFunction, MTLCompileOptions, MTLDataType,
    MTLDepthStencilDescriptor, MTLDepthStencilState, MTLDevice, MTLFunction, MTLFunctionConstantValues,
    MTLGPUFamily, MTLLibrary, MTLPixelFormat, MTLPrimitiveTopologyClass, MTLRenderPipelineDescriptor,
    MTLRenderPipelineState, MTLSamplerAddressMode, MTLSamplerDescriptor, MTLSamplerMinMagFilter,
    MTLSamplerMipFilter, MTLSamplerState,
};
use std::ptr::NonNull;
use thrust_core::{Error, Result};
use thrust_raster::Quality;
use thrust_raster::backend::Look;

const SOURCE: &str = concat!(
    include_str!("../shaders/frame.metal"),
    include_str!("../shaders/shade.metal"),
    include_str!("../shaders/light.metal"),
    include_str!("../shaders/vertex.metal"),
    include_str!("../shaders/surface.metal"),
    include_str!("../shaders/water.metal"),
    include_str!("../shaders/screen.metal"),
);

pub(crate) type Pipeline = Retained<ProtocolObject<dyn MTLRenderPipelineState>>;
pub(crate) type DepthState = Retained<ProtocolObject<dyn MTLDepthStencilState>>;
type Library = Retained<ProtocolObject<dyn MTLLibrary>>;
type Function = Retained<ProtocolObject<dyn MTLFunction>>;

pub(crate) struct Shaders {
    library: Library,
    pub shadow_depth: DepthState,
    pub solid_depth: DepthState,
    pub behind_depth: DepthState,
}

pub(crate) struct Pipelines {
    early: Vec<Pipeline>,
    solid: Vec<Pipeline>,
    shadow: Vec<Pipeline>,
    pub water: Pipeline,
    pub sky: Pipeline,
    pub copy: Pipeline,
    pub sampler: Retained<ProtocolObject<dyn MTLSamplerState>>,
}

#[derive(Clone, Copy, Default)]
struct Variant {
    skinned: bool,
    cutout: bool,
    bumpy: bool,
}

struct Plan<'a> {
    vertex: &'a str,
    fragment: Option<&'a str>,
    variant: Variant,
    color: Option<MTLPixelFormat>,
    depth: Option<MTLPixelFormat>,
    samples: u32,
    blended: bool,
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
        let source = NSString::from_str(SOURCE);
        let options = MTLCompileOptions::new();
        options.setPreserveInvariance(true);
        let library = gpu
            .newLibraryWithSource_options_error(&source, Some(&options))
            .map_err(failed("library"))?;
        let depth = |compare, write| {
            let descriptor = MTLDepthStencilDescriptor::new();
            descriptor.setDepthCompareFunction(compare);
            descriptor.setDepthWriteEnabled(write);
            gpu.newDepthStencilStateWithDescriptor(&descriptor)
                .ok_or_else(|| Error::new("metal.shader", "no depth state"))
        };
        Ok(Self {
            library,
            shadow_depth: depth(MTLCompareFunction::LessEqual, true)?,
            solid_depth: depth(MTLCompareFunction::GreaterEqual, true)?,
            behind_depth: depth(MTLCompareFunction::GreaterEqual, false)?,
        })
    }

    fn function(&self, name: &str, variant: Variant, quality: &Quality) -> Result<Function> {
        let values = MTLFunctionConstantValues::new();
        for (index, flag) in [variant.skinned, variant.cutout, variant.bumpy]
            .iter()
            .enumerate()
        {
            let value = NonNull::from(flag).cast();
            unsafe { values.setConstantValue_type_atIndex(value, MTLDataType::Bool, index) };
        }
        let numbers = [
            quality.shadow_cascades as i32,
            quality.shadow_taps as i32,
            quality.lamp_layers() as i32,
        ];
        for (index, number) in numbers.iter().enumerate() {
            let value = NonNull::from(number).cast();
            unsafe { values.setConstantValue_type_atIndex(value, MTLDataType::Int, index + 3) };
        }
        self.library
            .newFunctionWithName_constantValues_error(&NSString::from_str(name), &values)
            .map_err(failed(name))
    }

    fn pipeline(&self, gpu: &Gpu, plan: &Plan, quality: &Quality) -> Result<Pipeline> {
        let descriptor = MTLRenderPipelineDescriptor::new();
        let vertex = self.function(plan.vertex, plan.variant, quality)?;
        descriptor.setLabel(Some(&NSString::from_str(plan.fragment.unwrap_or(plan.vertex))));
        descriptor.setVertexFunction(Some(&vertex));
        if let Some(name) = plan.fragment {
            let fragment = self.function(name, plan.variant, quality)?;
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
            if plan.fragment.is_none() {
                color.setWriteMask(MTLColorWriteMask::None);
            }
            color.setBlendingEnabled(plan.blended);
            color.setSourceRGBBlendFactor(MTLBlendFactor::SourceAlpha);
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
            variant: Variant::default(),
            color: Some(PICTURE),
            depth: Some(DEPTH),
            samples: quality.samples,
            blended: false,
        };
        let build = |plan: Plan| shaders.pipeline(gpu, &plan, quality);
        let solid = (0..8).map(|index| {
            build(Plan {
                variant: Variant {
                    skinned: index & 4 != 0,
                    cutout: index & 2 != 0,
                    bumpy: index & 1 != 0,
                },
                ..lit
            })
        });
        let hides_covered = gpu.supportsFamily(MTLGPUFamily::Apple1);
        let early = [false, true]
            .into_iter()
            .filter(|_| !hides_covered)
            .map(|skinned| {
                build(Plan {
                    fragment: None,
                    variant: Variant {
                        skinned,
                        ..Variant::default()
                    },
                    ..lit
                })
            });
        let shadow = (0..4).map(|index| {
            let cutout = index & 1 != 0;
            build(Plan {
                vertex: "shadow_vertex",
                fragment: cutout.then_some("shadow_fragment"),
                variant: Variant {
                    skinned: index & 2 != 0,
                    cutout,
                    bumpy: false,
                },
                color: None,
                depth: Some(shadow_format(quality)),
                samples: 1,
                blended: false,
            })
        });
        Ok(Self {
            early: early.collect::<Result<_>>()?,
            solid: solid.collect::<Result<_>>()?,
            shadow: shadow.collect::<Result<_>>()?,
            water: build(Plan {
                fragment: Some("water_fragment"),
                blended: true,
                ..lit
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

    pub fn of(&self, look: Look) -> &Pipeline {
        if look.water {
            return &self.water;
        }
        &self.solid[usize::from(look.skinned) * 4 + usize::from(look.cutout) * 2 + usize::from(look.bumpy)]
    }

    pub fn early_of(&self, look: Look) -> Option<&Pipeline> {
        if look.cutout {
            return None;
        }
        self.early.get(usize::from(look.skinned))
    }

    pub fn shadow_of(&self, look: Look) -> &Pipeline {
        &self.shadow[usize::from(look.skinned) * 2 + usize::from(look.cutout)]
    }
}

fn sampler(gpu: &Gpu, quality: &Quality) -> Result<Retained<ProtocolObject<dyn MTLSamplerState>>> {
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
