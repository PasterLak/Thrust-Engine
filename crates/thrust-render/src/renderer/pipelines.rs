use super::shaders::{COMPUTE, Shader, launched_path, load, own_surfaces};
use crate::place::Place;
use crate::scene::MaterialFlags;
use thrust_asset::AssetStore;
use thrust_core::{Error, Result};
use thrust_gpu::{Blend, DrawPipeline, Format, Gpu, MeshPipeline, PipelineId};
use thrust_scene::{MOST_SURFACE_SHADERS, SurfaceShader};
use thrust_shader::ChangedShader;

const SCREENS: [Format; 2] = [Format::Rgba8Unorm, Format::Rgba16Float];
const QUADS: usize = 2;
const SPRITES: usize = 4;
const RUTS: usize = 6;
const CASTERS: usize = 8;
const PARTICLES: usize = 10;
const LAMPS: usize = 12;
const SUN: usize = 14;
const SUN_CLEAR: usize = 15;
const FLAT_CODES: usize = 16;
const LAYERS: [Blend; 2] = [Blend::Over, Blend::Cover];
const PRESSES: [Blend; 2] = [Blend::Screen, Blend::Scale];
const OUTDOORS: [Shader; 6] = [
    Shader::Gbuffer,
    Shader::Lighting,
    Shader::LightingShared,
    Shader::LightingPlain,
    Shader::Compose,
    Shader::Glass,
];
const INDOORS: [Shader; 5] = [
    Shader::InteriorGbuffer,
    Shader::InteriorLighting,
    Shader::InteriorCompose,
    Shader::InteriorShade,
    Shader::LampCasters,
];
const QUIET: usize = 6;
const QUIET_TOO: [Shader; 8] = [
    Shader::Gbuffer,
    Shader::Lighting,
    Shader::LightingShared,
    Shader::LightingPlain,
    Shader::Compose,
    Shader::Shade,
    Shader::ShadePlain,
    Shader::Post,
];
const ON_DEMAND: [Shader; 11] = [
    Shader::Windows,
    Shader::Path,
    Shader::PathFilter,
    Shader::Keep,
    Shader::Flow,
    Shader::Between,
    Shader::SmokeSolid,
    Shader::Smoke,
    Shader::ParticleStepPlain,
    Shader::ParticleGather,
    Shader::ParticleLamps,
];

#[derive(Clone, Copy)]
pub(super) enum Flat {
    Lines,
    Sheet,
}

#[derive(Default)]
struct FlatPipeline {
    codes: Vec<Vec<u32>>,
    made: Option<(PipelineId, Format)>,
}

pub(super) struct Pipelines {
    compute: Vec<Option<PipelineId>>,
    quiet: Vec<(Shader, PipelineId)>,
    asleep: Vec<(usize, Vec<u32>)>,
    pub clusters: Option<[PipelineId; 2]>,
    pub roofs: Option<[PipelineId; 2]>,
    pub sun: Option<[PipelineId; 2]>,
    pub sun_clear: Option<PipelineId>,
    pub lamps: Option<[PipelineId; 2]>,
    pub particles: PipelineId,
    flat: [FlatPipeline; 2],
    quads: [PipelineId; 2],
    pub sprites: [PipelineId; 2],
    pub ruts: [PipelineId; 2],
    constants: [u32; 7],
    features: MaterialFlags,
    pub own: Option<String>,
    pub looks: usize,
    pub launched: bool,
}

fn tested(mut constants: [u32; 7], cutout: u32) -> [u32; 7] {
    constants[2] = cutout;
    constants
}

fn hushed(mut constants: [u32; 7]) -> [u32; 7] {
    constants[QUIET] = 1;
    constants
}

fn traces(code: &[u32]) -> bool {
    const HEADER: usize = 5;
    const CAPABILITY: u32 = 2 << 16 | 17;
    const RAY_QUERY: u32 = 4472;
    let listed = code.get(HEADER..).unwrap_or_default().as_chunks::<2>().0.iter();
    listed
        .take_while(|words| words[0] == CAPABILITY)
        .any(|words| words[1] == RAY_QUERY)
}

type Recipe = for<'a> fn(&'a [Vec<u32>], &'a [u32]) -> MeshPipeline<'a>;

fn drawing<'a>(codes: &'a [Vec<u32>], constants: &'a [u32]) -> MeshPipeline<'a> {
    MeshPipeline {
        mesh: &codes[0],
        fragment: &codes[1],
        color: Some(Format::R32Uint),
        depth: Some(Format::Depth32Float),
        covers: false,
        constants,
    }
}

fn casting<'a>(codes: &'a [Vec<u32>], constants: &'a [u32]) -> MeshPipeline<'a> {
    MeshPipeline {
        mesh: &codes[CASTERS],
        fragment: &codes[CASTERS + 1],
        color: None,
        ..drawing(codes, constants)
    }
}

fn lighting<'a>(codes: &'a [Vec<u32>], constants: &'a [u32]) -> MeshPipeline<'a> {
    MeshPipeline {
        mesh: &codes[SUN],
        ..casting(codes, constants)
    }
}

fn emptying<'a>(codes: &'a [Vec<u32>], constants: &'a [u32]) -> MeshPipeline<'a> {
    MeshPipeline {
        mesh: &codes[SUN_CLEAR],
        covers: true,
        ..casting(codes, constants)
    }
}

fn shining<'a>(codes: &'a [Vec<u32>], constants: &'a [u32]) -> MeshPipeline<'a> {
    MeshPipeline {
        mesh: &codes[LAMPS],
        fragment: &codes[LAMPS + 1],
        color: None,
        depth: Some(Format::Depth16),
        ..drawing(codes, constants)
    }
}

fn floating<'a>(codes: &'a [Vec<u32>], constants: &'a [u32]) -> DrawPipeline<'a> {
    DrawPipeline {
        constants,
        ..covering(codes, PARTICLES, Format::Rgba16Float, Blend::Cover)
    }
}

fn covering(codes: &[Vec<u32>], first: usize, color: Format, blend: Blend) -> DrawPipeline<'_> {
    DrawPipeline {
        vertex: &codes[first],
        fragment: &codes[first + 1],
        color,
        blend,
        constants: &[],
    }
}

pub(super) fn keep_pipelines(gpu: &mut Gpu) {
    let _ = gpu.keep_pipelines();
}

impl FlatPipeline {
    fn desc<'a>(&'a self, color: Format, constants: &'a [u32]) -> DrawPipeline<'a> {
        DrawPipeline {
            vertex: &self.codes[0],
            fragment: &self.codes[1],
            color,
            blend: Blend::Over,
            constants,
        }
    }
}

impl Pipelines {
    pub fn flat(&self, kind: Flat) -> Option<PipelineId> {
        self.flat[kind as usize].made.map(|(id, _)| id)
    }

    pub fn wake_flat(&mut self, gpu: &mut Gpu, kind: Flat, color: Format) -> Result<()> {
        let flat = &mut self.flat[kind as usize];
        let desc = flat.desc(color, &self.constants[..2]);
        let id = match flat.made {
            Some((_, made)) if made == color => return Ok(()),
            Some((id, _)) => {
                gpu.replace_draw_pipeline(id, &desc)?;
                id
            }
            None => gpu.create_draw_pipeline(&desc)?,
        };
        flat.made = Some((id, color));
        keep_pipelines(gpu);
        Ok(())
    }

    pub fn new(gpu: &mut Gpu, store: &AssetStore, place: Place) -> Result<Self> {
        let features = if place == Place::Rooms {
            MaterialFlags::INDOOR
        } else {
            MaterialFlags::ALL
        };
        let made = Self::prepare(gpu, store, place, features, &[])?;
        gpu.finish_pipelines()?;
        Ok(made)
    }

    pub fn prepare(
        gpu: &mut Gpu,
        store: &AssetStore,
        place: Place,
        features: MaterialFlags,
        looks: &[SurfaceShader],
    ) -> Result<Self> {
        if looks.len() > MOST_SURFACE_SHADERS {
            return Err(Error::new("render.limit", "too many surface shaders"));
        }
        let features = match looks {
            [] => features,
            _ => features | MaterialFlags::TEXTURED | MaterialFlags::GILDED,
        };
        let own = own_surfaces(looks);
        let constants = [
            u32::from(place != Place::World),
            u32::from(cfg!(not(windows))),
            0,
            features.0 as u32,
            (features.0 >> 32) as u32,
            u32::from(place == Place::Rooms),
            0,
        ];
        let mut shaders = load(store, own.as_deref(), &constants)?;
        let mut codes = shaders.split_off(COMPUTE.len());
        let launch = gpu.caps().launches.filter(|_| place != Place::Rooms);
        let path = launch.and_then(|kind| launched_path(store, own.as_deref(), &constants, kind).ok());
        let launched = path.is_some();
        if let Some(path) = path {
            shaders[Shader::Path as usize] = path;
        }
        let sheet = codes.split_off(FLAT_CODES + 2);
        let flat = [codes.split_off(FLAT_CODES), sheet].map(|codes| FlatPipeline { codes, made: None });
        let unused = if place == Place::Rooms {
            &OUTDOORS[..]
        } else {
            &INDOORS
        };
        let rays = gpu.caps().rays;
        let asleep: Vec<_> = (0..shaders.len())
            .filter(|index| {
                let listed = ON_DEMAND
                    .iter()
                    .chain(unused)
                    .any(|shader| *shader as usize == *index);
                listed || !rays && traces(&shaders[*index])
            })
            .collect();
        let asleep: Vec<_> = asleep
            .into_iter()
            .map(|index| (index, std::mem::take(&mut shaders[index])))
            .collect();
        let (calm, calm_codes): (Vec<_>, Vec<_>) = QUIET_TOO
            .into_iter()
            .map(|shader| (shader, shaders[shader as usize].clone()))
            .filter(|(_, code)| !code.is_empty())
            .unzip();
        let wanted: Vec<_> = shaders.iter().map(|code| !code.is_empty()).collect();
        shaders.retain(|code| !code.is_empty());
        let mut ids = gpu.start_pipelines(shaders, constants.to_vec())?.into_iter();
        let made = gpu.start_pipelines(calm_codes, hushed(constants).to_vec())?;
        let quiet = calm.into_iter().zip(made).collect();
        let compute = wanted
            .iter()
            .map(|wanted| wanted.then(|| ids.next()).flatten())
            .collect();
        let supported = gpu.caps().mesh_shaders;
        let mut create =
            |recipe: Recipe, cutout| gpu.create_mesh_pipeline(&recipe(&codes, &tested(constants, cutout)));
        let mut pair = |recipe: Recipe, wanted: bool| -> Result<_> {
            Ok(if supported && wanted {
                Some([create(recipe, 0)?, create(recipe, 1)?])
            } else {
                None
            })
        };
        let clusters = pair(drawing, true)?;
        let roofs = pair(casting, place != Place::Rooms)?;
        let sun = pair(lighting, place != Place::Rooms)?;
        let lamps = pair(shining, place == Place::Rooms)?;
        let sun_clear = match sun {
            Some(_) => Some(gpu.create_mesh_pipeline(&emptying(&codes, &constants))?),
            None => None,
        };
        let particles = gpu.create_draw_pipeline(&floating(&codes, &constants[..2]))?;
        let mut cover =
            |first, color, blend| gpu.create_draw_pipeline(&covering(&codes, first, color, blend));
        let mut quad = |color| cover(QUADS, color, Blend::Over);
        let quads = [quad(SCREENS[0])?, quad(SCREENS[1])?];
        let mut sprite = |blend| cover(SPRITES, Format::Rgba16Float, blend);
        let sprites = [sprite(LAYERS[0])?, sprite(LAYERS[1])?];
        let mut rut = |blend| cover(RUTS, Format::Rg16Float, blend);
        let ruts = [rut(PRESSES[0])?, rut(PRESSES[1])?];
        Ok(Self {
            compute,
            quiet,
            asleep,
            clusters,
            roofs,
            sun,
            sun_clear,
            lamps,
            particles,
            flat,
            quads,
            sprites,
            ruts,
            constants,
            features,
            own,
            looks: looks.len(),
            launched,
        })
    }

    pub fn constants(&self) -> [u32; 7] {
        self.constants
    }

    pub fn features(&self) -> MaterialFlags {
        self.features
    }

    pub fn ensure(&mut self, gpu: &mut Gpu, shader: Shader) -> Result<()> {
        let sleeping = self
            .asleep
            .iter()
            .position(|(index, _)| *index == shader as usize);
        let Some(place) = sleeping else {
            return Ok(());
        };
        if !gpu.caps().rays && traces(&self.asleep[place].1) {
            return Err(Error::new(
                "render.rays",
                format!("{shader:?} needs a graphics card with ray tracing"),
            ));
        }
        let (index, code) = self.asleep.swap_remove(place);
        self.compute[index] = if self.launched && index == Shader::Path as usize {
            Some(gpu.create_launch_pipeline(&code, &self.constants)?)
        } else {
            gpu.create_pipelines(&[code], &self.constants)?.pop()
        };
        keep_pipelines(gpu);
        Ok(())
    }

    pub fn replace(
        &mut self,
        gpu: &mut Gpu,
        mut changes: Vec<ChangedShader>,
        codes: &mut [Vec<u32>],
    ) -> Result<()> {
        if self.launched {
            changes.retain(|change| change.index != Shader::Path as usize);
        }
        for (index, code) in &mut self.asleep {
            if let Some(place) = changes.iter().position(|change| change.index == *index) {
                *code = changes.swap_remove(place).code;
            }
        }
        let (computed, drawn): (Vec<_>, Vec<_>) = changes
            .into_iter()
            .partition(|change| change.index < COMPUTE.len());
        if !computed.is_empty() {
            let calm = |change: &ChangedShader| {
                let (_, id) = self
                    .quiet
                    .iter()
                    .find(|(shader, _)| *shader as usize == change.index)?;
                Some((*id, change.code.clone()))
            };
            let (ids, shaders): (Vec<_>, Vec<_>) = computed.iter().filter_map(calm).unzip();
            gpu.replace_pipelines(&ids, &shaders, &hushed(self.constants))?;
            let made = |change: ChangedShader| Some((self.compute[change.index]?, change.code));
            let (ids, shaders): (Vec<_>, Vec<_>) = computed.into_iter().filter_map(made).unzip();
            gpu.replace_pipelines(&ids, &shaders, &self.constants)?;
        }
        if drawn.is_empty() {
            return Ok(());
        }
        for change in drawn {
            let index = change.index - COMPUTE.len();
            match index.checked_sub(FLAT_CODES) {
                Some(index) => self.flat[index / 2].codes[index % 2] = change.code,
                None => codes[index] = change.code,
            }
        }
        self.replace_drawing(gpu, codes)
    }

    fn replace_drawing(&self, gpu: &mut Gpu, codes: &[Vec<u32>]) -> Result<()> {
        for flat in &self.flat {
            if let Some((id, color)) = flat.made {
                gpu.replace_draw_pipeline(id, &flat.desc(color, &self.constants[..2]))?;
            }
        }
        gpu.replace_draw_pipeline(self.particles, &floating(codes, &self.constants[..2]))?;
        let pairs = [
            (self.clusters, drawing as Recipe),
            (self.roofs, casting),
            (self.sun, lighting),
            (self.lamps, shining),
        ];
        for (pair, recipe) in pairs {
            for (cutout, id) in pair.iter().flatten().enumerate() {
                gpu.replace_mesh_pipeline(*id, &recipe(codes, &tested(self.constants, cutout as u32)))?;
            }
        }
        if let Some(id) = self.sun_clear {
            gpu.replace_mesh_pipeline(id, &emptying(codes, &self.constants))?;
        }
        for (color, id) in SCREENS.into_iter().zip(self.quads) {
            gpu.replace_draw_pipeline(id, &covering(codes, QUADS, color, Blend::Over))?;
        }
        for (blend, id) in LAYERS.into_iter().zip(self.sprites) {
            let desc = covering(codes, SPRITES, Format::Rgba16Float, blend);
            gpu.replace_draw_pipeline(id, &desc)?;
        }
        for (blend, id) in PRESSES.into_iter().zip(self.ruts) {
            gpu.replace_draw_pipeline(id, &covering(codes, RUTS, Format::Rg16Float, blend))?;
        }
        Ok(())
    }

    pub fn quiet(&self, shader: Shader) -> Option<PipelineId> {
        let found = self.quiet.iter().find(|(quiet, _)| *quiet == shader);
        found.map(|(_, id)| *id)
    }

    pub fn compute(&self, shader: Shader) -> Result<PipelineId> {
        let missing = || Error::new("render.pipeline", format!("{shader:?} is not compiled"));
        self.compute[shader as usize].ok_or_else(missing)
    }

    pub fn quads(&self, wide: bool) -> PipelineId {
        self.quads[usize::from(wide)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shaders_with_ray_queries_are_told_by_their_capabilities() {
        let header = [0x0723_0203, 0, 0, 0, 0];
        let shader = |capabilities: &[u32]| -> Vec<u32> {
            let listed = capabilities.iter().flat_map(|id| [2 << 16 | 17, *id]);
            header.into_iter().chain(listed).chain([4472, 4472]).collect()
        };
        assert!(traces(&shader(&[1, 4472])));
        assert!(!traces(&shader(&[1, 11])));
        assert!(!traces(&[]));
    }
}
