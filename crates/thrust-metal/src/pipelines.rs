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
const REFLECT_MAPS: &str = include_str!("../shaders/reflect.maps.metal");
const FLIGHT_MAPS: &str = include_str!("../shaders/flight.maps.metal");
const GLOBES_MAPS: &str = include_str!("../shaders/globes.maps.metal");
const MAIN: &str = include_str!("../shaders/main.metal");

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
    pub empty_depth: DepthState,
}

pub(crate) struct Pipelines {
    early: Vec<Pipeline>,
    solid: Vec<Pipeline>,
    shadow: Vec<Pipeline>,
    water: Pipeline,
    still_water: Pipeline,
    veil: Pipeline,
    tint: Pipeline,
    glass: Pipeline,
    pub paint: Pipeline,
    pub speck: Pipeline,
    pub board: Pipeline,
    pub overlay: Pipeline,
    pub soil: Pipeline,
    pub empty: Pipeline,
    pub sky: Pipeline,
    pub copy: Pipeline,
    pub sampler: Sampler,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Blend {
    None,
    Alpha,
    Over,
    Filter,
    Add,
}

struct Plan<'a> {
    vertex: &'a str,
    fragment: Option<&'a str>,
    look: Look,
    color: Option<MTLPixelFormat>,
    depth: Option<MTLPixelFormat>,
    samples: u32,
    blend: Blend,
    painted: bool,
}

impl Blend {
    fn factors(self) -> [MTLBlendFactor; 4] {
        use MTLBlendFactor as Factor;
        let rest = Factor::OneMinusSourceAlpha;
        match self {
            Self::None => [Factor::One, Factor::Zero, Factor::One, Factor::Zero],
            Self::Alpha => [Factor::SourceAlpha, rest, Factor::One, rest],
            Self::Over => [Factor::One, rest, Factor::One, rest],
            Self::Filter => [
                Factor::Zero,
                Factor::SourceColor,
                Factor::Zero,
                Factor::SourceAlpha,
            ],
            Self::Add => [Factor::One; 4],
        }
    }
}

fn library_source() -> String {
    use shaders::{
        BLOCKS, BOARD, COPY, CUTOUT, FLIGHT, GLASS, GLOBES, GROUND, LAYERS, LIGHT, NOISE, PAINT, PATCH,
        PLACE, REFLECT, SHADE, SKY, SPACE, SPECK, STUDIO, SURFACE, SWARM, VEIL, WATER,
    };
    let mut text = [DIALECT, BLOCKS, SWARM, SPACE].concat();
    let lit = [
        SKY_MAPS,
        LIGHT_MAPS,
        HOLE_MAPS,
        SURFACE_MAPS,
        REFLECT_MAPS,
        NOISE,
        SHADE,
        STUDIO,
        LIGHT,
        LAYERS,
        REFLECT,
    ]
    .concat();
    let groups: [(&str, &[&str]); 12] = [
        ("Place", &[PLACE_MAPS, NOISE, PLACE, PATCH]),
        ("Holes", &[HOLE_MAPS, CUTOUT]),
        ("Sky", &[SKY_MAPS, GLOBES_MAPS, NOISE, SHADE, STUDIO, GLOBES, SKY]),
        (
            "Soil",
            &[
                SKY_MAPS,
                LIGHT_MAPS,
                GLOBES_MAPS,
                NOISE,
                SHADE,
                STUDIO,
                LIGHT,
                GLOBES,
                GROUND,
            ],
        ),
        ("Water", &[SKY_MAPS, LIGHT_MAPS, NOISE, SHADE, LIGHT, WATER]),
        ("Shading", &[&lit, SURFACE, PAINT]),
        ("Glass", &[&lit, GLASS]),
        ("Veil", &[SKY_MAPS, HOLE_MAPS, NOISE, VEIL]),
        ("Flight", &[FLIGHT_MAPS, FLIGHT]),
        ("Specks", &[SKY_MAPS, NOISE, SHADE, SPECK]),
        ("Board", &["constant Frame& frame;\n", COPY_MAPS, BOARD]),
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
            empty_depth: depth(MTLCompareFunction::Always, true)?,
        })
    }

    fn function(&self, name: &str, plan: &Plan, quality: &Quality) -> Result<Function> {
        let values = MTLFunctionConstantValues::new();
        let look = plan.look;
        let flags = [
            (0, look.skinned),
            (1, look.cutout),
            (2, look.bumpy),
            (6, look.layered),
            (7, quality.studio),
            (8, look.veil),
            (9, quality.roofs && !quality.studio),
            (10, quality.reflections > 0),
            (11, quality.mirror_scale > 0.0),
            (12, quality.lamp_shadows > 0),
            (13, plan.painted),
        ];
        for (index, flag) in &flags {
            let value = NonNull::from(flag).cast();
            unsafe { values.setConstantValue_type_atIndex(value, MTLDataType::Bool, *index) };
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
        let vertex = self.function(plan.vertex, plan, quality)?;
        descriptor.setLabel(Some(&NSString::from_str(plan.fragment.unwrap_or(plan.vertex))));
        descriptor.setVertexFunction(Some(&vertex));
        if let Some(name) = plan.fragment {
            let fragment = self.function(name, plan, quality)?;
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
            let [source, below, source_alpha, below_alpha] = plan.blend.factors();
            color.setBlendingEnabled(plan.blend != Blend::None);
            color.setSourceRGBBlendFactor(source);
            color.setDestinationRGBBlendFactor(below);
            color.setSourceAlphaBlendFactor(source_alpha);
            color.setDestinationAlphaBlendFactor(below_alpha);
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
            blend: Blend::None,
            painted: false,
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
                blend: Blend::None,
                painted: false,
            })
        });
        Ok(Self {
            early: early.collect::<Result<_>>()?,
            solid: solid.collect::<Result<_>>()?,
            shadow: shadow.collect::<Result<_>>()?,
            water: build(Plan {
                fragment: Some("water_fragment"),
                blend: Blend::Alpha,
                ..lit
            })?,
            still_water: build(Plan {
                fragment: Some("water_fragment"),
                ..lit
            })?,
            veil: build(Plan {
                fragment: Some("veil_fragment"),
                look: Look {
                    veil: true,
                    ..lit.look
                },
                blend: Blend::Over,
                ..lit
            })?,
            tint: build(Plan {
                fragment: Some("tint_fragment"),
                blend: Blend::Filter,
                ..lit
            })?,
            glass: build(Plan {
                fragment: Some("glass_fragment"),
                blend: Blend::Add,
                ..lit
            })?,
            paint: build(Plan {
                fragment: Some("paint_fragment"),
                blend: Blend::Alpha,
                painted: true,
                ..lit
            })?,
            speck: build(Plan {
                vertex: "speck_vertex",
                fragment: Some("speck_fragment"),
                blend: Blend::Over,
                ..lit
            })?,
            board: build(Plan {
                vertex: "board_vertex",
                fragment: Some("board_fragment"),
                blend: Blend::Alpha,
                ..lit
            })?,
            overlay: build(Plan {
                vertex: "screen_vertex",
                fragment: Some("overlay_fragment"),
                color: Some(if windowed { SCREEN } else { PICTURE }),
                depth: None,
                samples: 1,
                blend: Blend::Alpha,
                ..lit
            })?,
            soil: build(Plan {
                vertex: "soil_vertex",
                fragment: Some("soil_fragment"),
                ..lit
            })?,
            empty: build(Plan {
                vertex: "screen_vertex",
                fragment: None,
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

    pub fn of(&self, step: Step, look: Look, probe: bool) -> &Pipeline {
        match step {
            Step::Shadow(_) | Step::LampShadow(_) => &self.shadow[look.index() % Look::DEPTH_COUNT],
            Step::Early => &self.early[usize::from(look.skinned)],
            Step::Tint => &self.tint,
            Step::Glass => &self.glass,
            _ if look.water && probe => &self.still_water,
            _ if look.water => &self.water,
            _ if look.veil => &self.veil,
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
