#![allow(unsafe_code)]

use crate::context::{Gpu, SCREEN};
use crate::source::{dressed_source, flock_source, library_source};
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
use thrust_raster::backend::{Look, Step};
use thrust_raster::{Quality, SurfaceShader};

pub(crate) type Pipeline = Retained<ProtocolObject<dyn MTLRenderPipelineState>>;
pub(crate) type DepthState = Retained<ProtocolObject<dyn MTLDepthStencilState>>;
pub(crate) type Sampler = Retained<ProtocolObject<dyn MTLSamplerState>>;
type Library = Retained<ProtocolObject<dyn MTLLibrary>>;
type Function = Retained<ProtocolObject<dyn MTLFunction>>;

pub(crate) struct Shaders {
    library: Library,
    flock: Library,
    dressed: Vec<(SurfaceShader, Library)>,
    switches: String,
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
    pub trail: Pipeline,
    pub speck_shadow: Pipeline,
    pub board: Pipeline,
    pub overlay: Pipeline,
    pub soil: Pipeline,
    pub empty: Pipeline,
    pub sky: Pipeline,
    pub copy: Pipeline,
    pub finish: Pipeline,
    pub contacts: Pipeline,
    pub smooth_contacts: Pipeline,
    pub splat: Pipeline,
    pub soil_cast: Pipeline,
    pub own: Vec<[Pipeline; 2]>,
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

#[derive(Clone, Copy)]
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

pub(crate) fn failed(name: &str) -> impl FnOnce(Retained<NSError>) -> Error {
    move |error| {
        Error::new(
            "metal.shader",
            format!("{name}: {}", error.localizedDescription()),
        )
    }
}

fn library(gpu: &Gpu, name: &str, source: &str) -> Result<Library> {
    let options = MTLCompileOptions::new();
    options.setPreserveInvariance(true);
    gpu.newLibraryWithSource_options_error(&NSString::from_str(source), Some(&options))
        .map_err(failed(name))
}

fn switches(quality: &Quality) -> String {
    let passes = [
        ("OCCLUSION", u32::from(quality.occlusion)),
        ("SOFT_SHADOWS", u32::from(quality.soft_shadows)),
        ("SHAFTS", quality.shafts),
        ("MOTION_BLUR", quality.motion_blur),
    ];
    let wanted = passes.iter().filter(|(_, value)| *value > 0);
    wanted
        .map(|(name, value)| format!("#define {name} {value}\n"))
        .collect()
}

fn dressed_plan(quality: &Quality, skinned: bool) -> Plan<'static> {
    let look = Look {
        skinned,
        cutout: true,
        bumpy: quality.normal_maps,
        layered: true,
        ..Look::numbered(0)
    };
    Plan { look, ..lit(quality) }
}

fn lit(quality: &Quality) -> Plan<'static> {
    Plan {
        vertex: "mesh_vertex",
        fragment: Some("surface_fragment"),
        look: Look::numbered(0),
        color: Some(PICTURE),
        depth: Some(DEPTH),
        samples: quality.samples,
        blend: Blend::None,
        painted: false,
    }
}

fn function(name: &str, plan: &Plan, quality: &Quality, library: &Library) -> Result<Function> {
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
    library
        .newFunctionWithName_constantValues_error(&NSString::from_str(name), &values)
        .map_err(failed(name))
}

fn dressed(gpu: &Gpu, switches: &str, shader: &SurfaceShader) -> Result<Library> {
    let name = format!("surface shader {}", shader.name);
    library(gpu, &name, &dressed_source(switches, &shader.source))
}

impl Shaders {
    pub fn new(gpu: &Gpu, quality: &Quality) -> Result<Self> {
        Self::with(gpu, switches(quality), &[])
    }

    pub fn changed(&self, gpu: &Gpu, quality: &Quality) -> Result<Option<Self>> {
        let wanted = switches(quality);
        if wanted == self.switches {
            return Ok(None);
        }
        Self::with(gpu, wanted, &self.dressed).map(Some)
    }

    pub fn dress(&mut self, gpu: &Gpu, quality: &Quality, shader: &SurfaceShader) -> Result<[Pipeline; 2]> {
        let made = dressed(gpu, &self.switches, shader)?;
        let pipelines = self.dressed_pipelines(gpu, quality, &made)?;
        self.dressed.push((shader.clone(), made));
        Ok(pipelines)
    }

    fn dressed_pipelines(&self, gpu: &Gpu, quality: &Quality, library: &Library) -> Result<[Pipeline; 2]> {
        let build = |skinned| self.pipeline_from(gpu, &dressed_plan(quality, skinned), quality, library);
        Ok([build(false)?, build(true)?])
    }

    fn with(gpu: &Gpu, switches: String, own: &[(SurfaceShader, Library)]) -> Result<Self> {
        let depth = |compare, write| {
            let descriptor = MTLDepthStencilDescriptor::new();
            descriptor.setDepthCompareFunction(compare);
            descriptor.setDepthWriteEnabled(write);
            gpu.newDepthStencilStateWithDescriptor(&descriptor)
                .ok_or_else(|| Error::new("metal.shader", "no depth state"))
        };
        Ok(Self {
            library: library(gpu, "library", &library_source(&switches))?,
            flock: library(gpu, "flock", &flock_source(&switches))?,
            dressed: own
                .iter()
                .map(|(shader, _)| Ok((shader.clone(), dressed(gpu, &switches, shader)?)))
                .collect::<Result<_>>()?,
            switches,
            shadow_depth: depth(MTLCompareFunction::LessEqual, true)?,
            solid_depth: depth(MTLCompareFunction::GreaterEqual, true)?,
            behind_depth: depth(MTLCompareFunction::GreaterEqual, false)?,
            empty_depth: depth(MTLCompareFunction::Always, true)?,
        })
    }

    fn pipeline(&self, gpu: &Gpu, plan: &Plan, quality: &Quality) -> Result<Pipeline> {
        let flying = plan.vertex.starts_with("speck_") || plan.vertex.starts_with("trail_");
        let library = if flying { &self.flock } else { &self.library };
        self.pipeline_from(gpu, plan, quality, library)
    }

    fn pipeline_from(
        &self,
        gpu: &Gpu,
        plan: &Plan,
        quality: &Quality,
        library: &Library,
    ) -> Result<Pipeline> {
        let descriptor = MTLRenderPipelineDescriptor::new();
        let vertex = function(plan.vertex, plan, quality, library)?;
        descriptor.setLabel(Some(&NSString::from_str(plan.fragment.unwrap_or(plan.vertex))));
        descriptor.setVertexFunction(Some(&vertex));
        if let Some(name) = plan.fragment {
            let fragment = function(name, plan, quality, library)?;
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
        let lit = lit(quality);
        let build = |plan: Plan| shaders.pipeline(gpu, &plan, quality);
        let over = |fragment, color| Plan {
            vertex: "screen_vertex",
            fragment: Some(fragment),
            color: Some(color),
            depth: None,
            samples: 1,
            ..lit
        };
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
        let flying = Plan {
            vertex: "speck_vertex",
            fragment: Some("speck_fragment"),
            blend: Blend::Over,
            ..lit
        };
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
                blend: Blend::None,
                ..flying
            })?,
            sky: build(Plan {
                vertex: "screen_vertex",
                fragment: Some("sky_fragment"),
                ..lit
            })?,
            copy: build(over("copy_fragment", if windowed { SCREEN } else { PICTURE }))?,
            finish: build(over("finish_fragment", if windowed { SCREEN } else { PICTURE }))?,
            contacts: build(over("contacts_fragment", PICTURE))?,
            smooth_contacts: build(over("smooth_fragment", PICTURE))?,
            splat: build(Plan {
                vertex: "splat_vertex",
                fragment: Some("splat_fragment"),
                blend: Blend::Over,
                ..lit
            })?,
            soil_cast: build(Plan {
                vertex: "soil_cast_vertex",
                fragment: None,
                color: None,
                depth: Some(shadow_format(quality)),
                samples: 1,
                ..lit
            })?,
            own: shaders
                .dressed
                .iter()
                .map(|(_, library)| shaders.dressed_pipelines(gpu, quality, library))
                .collect::<Result<_>>()?,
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
            _ if look.shader > 0 => &self.own[usize::from(look.shader) - 1][usize::from(look.skinned)],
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
