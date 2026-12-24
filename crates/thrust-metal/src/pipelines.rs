#![allow(unsafe_code)]

use crate::context::{Gpu, SCREEN};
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
use thrust_raster::shaders;

const DIALECT: &str = include_str!("../shaders/dialect.metal");
const PLACE_MAPS: &str = include_str!("../shaders/place.maps.metal");
const HOLE_MAPS: &str = include_str!("../shaders/hole.maps.metal");
const SKY_MAPS: &str = include_str!("../shaders/sky.maps.metal");
const LIGHT_MAPS: &str = include_str!("../shaders/light.maps.metal");
const SURFACE_MAPS: &str = include_str!("../shaders/surface.maps.metal");
const COPY_MAPS: &str = include_str!("../shaders/copy.maps.metal");
const MAIN: &str = include_str!("../shaders/main.metal");
const LOOKS: usize = 8;
const DEPTH_LOOKS: usize = 4;

pub(crate) type Pipeline = Retained<ProtocolObject<dyn MTLRenderPipelineState>>;
pub(crate) type DepthState = Retained<ProtocolObject<dyn MTLDepthStencilState>>;
pub(crate) type Sampler = Retained<ProtocolObject<dyn MTLSamplerState>>;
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
    water: Pipeline,
    pub sky: Pipeline,
    pub copy: Pipeline,
    pub sampler: Sampler,
}

struct Plan<'a> {
    vertex: &'a str,
    fragment: Option<&'a str>,
    look: Look,
    color: Option<MTLPixelFormat>,
    depth: Option<MTLPixelFormat>,
    samples: u32,
    blended: bool,
}

fn library_source() -> String {
    use shaders::{BLOCKS, COPY, CUTOUT, LIGHT, NOISE, PLACE, SHADE, SKY, STUDIO, SURFACE, WATER};
    let mut text = [DIALECT, BLOCKS].concat();
    let groups: [(&str, &[&str]); 6] = [
        ("Place", &[PLACE_MAPS, NOISE, PLACE]),
        ("Holes", &[HOLE_MAPS, CUTOUT]),
        ("Sky", &[SKY_MAPS, NOISE, SHADE, STUDIO, SKY]),
        ("Water", &[SKY_MAPS, LIGHT_MAPS, NOISE, SHADE, LIGHT, WATER]),
        (
            "Shading",
            &[
                SKY_MAPS,
                LIGHT_MAPS,
                HOLE_MAPS,
                SURFACE_MAPS,
                NOISE,
                SHADE,
                STUDIO,
                LIGHT,
                SURFACE,
            ],
        ),
        ("Copy", &[COPY_MAPS, COPY]),
    ];
    for (name, parts) in groups {
        text += &format!("struct {name} {{\n{}}};\n", parts.concat());
    }
    text + MAIN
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
        let source = NSString::from_str(&library_source());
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

    fn function(&self, name: &str, look: Look, quality: &Quality) -> Result<Function> {
        let values = MTLFunctionConstantValues::new();
        for (index, flag) in [look.skinned, look.cutout, look.bumpy].iter().enumerate() {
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
            color.setSourceRGBBlendFactor(MTLBlendFactor::SourceAlpha);
            color.setDestinationRGBBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
            color.setSourceAlphaBlendFactor(MTLBlendFactor::One);
            color.setDestinationAlphaBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
        }
        gpu.newRenderPipelineStateWithDescriptor_error(&descriptor)
            .map_err(failed(plan.fragment.unwrap_or(plan.vertex)))
    }
}

fn look(index: usize) -> Look {
    Look {
        water: false,
        veil: false,
        skinned: index & 2 != 0,
        cutout: index & 1 != 0,
        bumpy: index & 4 != 0,
    }
}

fn index(look: Look) -> usize {
    usize::from(look.bumpy) * 4 + usize::from(look.skinned) * 2 + usize::from(look.cutout)
}

impl Pipelines {
    pub fn new(gpu: &Gpu, shaders: &Shaders, quality: &Quality, windowed: bool) -> Result<Self> {
        let lit = Plan {
            vertex: "mesh_vertex",
            fragment: Some("surface_fragment"),
            look: look(0),
            color: Some(PICTURE),
            depth: Some(DEPTH),
            samples: quality.samples,
            blended: false,
        };
        let build = |plan: Plan| shaders.pipeline(gpu, &plan, quality);
        let holes = |look: Look| look.cutout.then_some("hole_fragment");
        let solid = (0..LOOKS).map(look).map(|look| build(Plan { look, ..lit }));
        let early = (0..DEPTH_LOOKS).step_by(2).map(look).map(|look| {
            build(Plan {
                vertex: "early_vertex",
                fragment: None,
                look,
                ..lit
            })
        });
        let shadow = (0..DEPTH_LOOKS).map(look).map(|look| {
            build(Plan {
                vertex: "shadow_vertex",
                fragment: holes(look),
                look,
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

    pub fn of(&self, step: Step, look: Look) -> &Pipeline {
        match step {
            Step::Shadow(_) => &self.shadow[index(look) % DEPTH_LOOKS],
            Step::Early => &self.early[usize::from(look.skinned)],
            _ if look.water => &self.water,
            _ => &self.solid[index(look)],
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
