use super::Renderer;
use crate::scene::MaterialFlags;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use thrust_asset::AssetStore;
use thrust_core::{Error, Result, bytemuck};
use thrust_gpu::{Blend, DrawPipeline, Format, Gpu, MeshPipeline, PipelineId};
use thrust_shader::{ChangedShader, Compiler, ShaderWatcher, Stage};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub(super) enum Shader {
    SkyMap,
    Gbuffer,
    Lighting,
    Temporal,
    Filter,
    Compose,
    Upscale,
    Exposure,
    Post,
    Animate,
    Deform,
    Shelter,
    Fog,
    FogSum,
    DlssInputs,
    NeuralInputs,
    NeuralResolve,
    CloudNoise,
    Windows,
    SeaTransform,
    SeaWaves,
    Trample,
    Path,
    LensTiles,
    Lens,
    PathFilter,
    Cull,
    Pyramid,
    Gather,
    LightingShared,
    GatherFilter,
    LightingPlain,
    Casters,
    Shade,
    ShelterPlain,
    FogPlain,
    ShadePlain,
    Smooth,
    Bloom,
}

const COMPUTE: [&str; 39] = [
    "sky_map",
    "gbuffer",
    "lighting",
    "temporal",
    "filter",
    "compose",
    "upscale",
    "exposure",
    "post",
    "animate",
    "deform",
    "shelter",
    "fog",
    "fog_sum",
    "dlss_inputs",
    "neural_inputs",
    "neural_resolve",
    "cloud_noise",
    "windows",
    "sea_transform",
    "sea_waves",
    "trample",
    "path",
    "lens_tiles",
    "lens",
    "path_filter",
    "cull",
    "pyramid",
    "gather",
    "lighting_shared",
    "gather_filter",
    "lighting_plain",
    "casters",
    "shade",
    "shelter_plain",
    "fog_plain",
    "shade_plain",
    "smooth",
    "bloom",
];
const DRAWING: [(&str, Stage); 10] = [
    ("cluster_mesh", Stage::Mesh),
    ("cluster_fragment", Stage::Fragment),
    ("quad_vertex", Stage::Vertex),
    ("quad_fragment", Stage::Fragment),
    ("sprite_vertex", Stage::Vertex),
    ("sprite_fragment", Stage::Fragment),
    ("rut_vertex", Stage::Vertex),
    ("rut_fragment", Stage::Fragment),
    ("shadow_mesh", Stage::Mesh),
    ("shadow_fragment", Stage::Fragment),
];

pub(super) struct Pipelines {
    compute: Vec<Option<PipelineId>>,
    pub clusters: Option<[PipelineId; 2]>,
    pub shadows: Option<[PipelineId; 2]>,
    quads: [PipelineId; 2],
    pub sprites: [PipelineId; 2],
    pub ruts: [PipelineId; 2],
    constants: [u32; 4],
    features: MaterialFlags,
    later: Option<Arc<AssetStore>>,
}

type Recipe = for<'a> fn(&'a [Vec<u32>], &'a [u32; 3]) -> MeshPipeline<'a>;

const SLOW: [Shader; 2] = [Shader::Windows, Shader::Path];

fn drawing<'a>(codes: &'a [Vec<u32>], constants: &'a [u32; 3]) -> MeshPipeline<'a> {
    MeshPipeline {
        mesh: &codes[0],
        fragment: &codes[1],
        color: Some(Format::R32Uint),
        depth: Format::Depth32Float,
        constants,
    }
}

fn casting<'a>(codes: &'a [Vec<u32>], constants: &'a [u32; 3]) -> MeshPipeline<'a> {
    MeshPipeline {
        mesh: &codes[CASTERS],
        fragment: &codes[CASTERS + 1],
        color: None,
        depth: Format::Depth32Float,
        constants,
    }
}

const SCREENS: [Format; 2] = [Format::Rgba8Unorm, Format::Rgba16Float];

const QUADS: usize = 2;
const SPRITES: usize = 4;
const RUTS: usize = 6;
const CASTERS: usize = 8;
const LAYERS: [Blend; 2] = [Blend::Over, Blend::Cover];
const PRESSES: [Blend; 2] = [Blend::Screen, Blend::Scale];

fn covering(codes: &[Vec<u32>], first: usize, color: Format, blend: Blend) -> DrawPipeline<'_> {
    DrawPipeline {
        vertex: &codes[first],
        fragment: &codes[first + 1],
        color,
        blend,
    }
}

impl Pipelines {
    pub fn new(gpu: &mut Gpu, store: &AssetStore, studio: bool) -> Result<Self> {
        let made = Self::start(gpu, store, studio, MaterialFlags::ALL, None)?;
        gpu.finish_pipelines()?;
        Ok(made)
    }

    pub fn prepare(gpu: &mut Gpu, store: &Arc<AssetStore>, features: MaterialFlags) -> Result<Self> {
        Self::start(gpu, store, false, features, Some(store.clone()))
    }

    fn start(
        gpu: &mut Gpu,
        store: &AssetStore,
        studio: bool,
        features: MaterialFlags,
        later: Option<Arc<AssetStore>>,
    ) -> Result<Self> {
        let mut shaders = load(store)?;
        let codes = shaders.split_off(COMPUTE.len());
        let constants = [u32::from(studio), u32::from(cfg!(not(windows))), 0, features.0];
        let skipped = |shader: usize| later.is_some() && SLOW.iter().any(|slow| *slow as usize == shader);
        let wanted = |(index, code)| (!skipped(index)).then_some(code);
        let shaders = shaders.into_iter().enumerate().filter_map(wanted).collect();
        let mut ids = gpu.start_pipelines(shaders, constants.to_vec())?.into_iter();
        let next = |shader| (!skipped(shader)).then(|| ids.next()).flatten();
        let compute = (0..COMPUTE.len()).map(next).collect();
        let supported = gpu.caps().mesh_shaders;
        let [studio, parked, ..] = constants;
        let mut create =
            |recipe: Recipe, cutout| gpu.create_mesh_pipeline(&recipe(&codes, &[studio, parked, cutout]));
        let mut pair = |recipe| -> Result<_> {
            Ok(if supported {
                Some([create(recipe, 0)?, create(recipe, 1)?])
            } else {
                None
            })
        };
        let (clusters, shadows) = (pair(drawing)?, pair(casting)?);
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
            clusters,
            shadows,
            quads,
            sprites,
            ruts,
            constants,
            features,
            later,
        })
    }

    pub fn features(&self) -> MaterialFlags {
        self.features
    }

    pub fn ensure(&mut self, gpu: &mut Gpu, shader: Shader) -> Result<()> {
        let place = &mut self.compute[shader as usize];
        if let (None, Some(store)) = (&place, &self.later) {
            let code = load(store)?.swap_remove(shader as usize);
            *place = gpu.create_pipelines(&[code], &self.constants)?.pop();
        }
        Ok(())
    }

    fn replace(&self, gpu: &mut Gpu, changes: Vec<ChangedShader>, codes: &mut [Vec<u32>]) -> Result<()> {
        let (computed, drawn): (Vec<_>, Vec<_>) = changes
            .into_iter()
            .partition(|change| change.index < COMPUTE.len());
        if !computed.is_empty() {
            let made = |change: ChangedShader| Some((self.compute[change.index]?, change.code));
            let (ids, shaders): (Vec<_>, Vec<_>) = computed.into_iter().filter_map(made).unzip();
            gpu.replace_pipelines(&ids, &shaders, &self.constants)?;
        }
        if drawn.is_empty() {
            return Ok(());
        }
        for change in drawn {
            codes[change.index - COMPUTE.len()] = change.code;
        }
        let [studio, parked, ..] = self.constants;
        for (pair, recipe) in [(self.clusters, drawing as Recipe), (self.shadows, casting)] {
            for (cutout, id) in pair.iter().flatten().enumerate() {
                gpu.replace_mesh_pipeline(*id, &recipe(codes, &[studio, parked, cutout as u32]))?;
            }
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

    pub fn compute(&self, shader: Shader) -> Result<PipelineId> {
        let missing = || Error::new("render.pipeline", format!("{shader:?} is not compiled"));
        self.compute[shader as usize].ok_or_else(missing)
    }

    pub fn quads(&self, wide: bool) -> PipelineId {
        self.quads[usize::from(wide)]
    }
}

pub(super) struct LiveShaders {
    watcher: ShaderWatcher,
    drawing: Vec<Vec<u32>>,
}

impl Renderer {
    pub fn shader_folder() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("shaders")
    }

    pub fn watch_shaders(&mut self, folder: &Path) -> Result<()> {
        let drawing = shader_compiler()?.compile_all(&DRAWING)?;
        let watcher = compiler_for(folder)?.watch(&Self::shader_folder(), all().collect())?;
        self.live = Some(LiveShaders { watcher, drawing });
        Ok(())
    }

    pub fn reload_shaders(&mut self, gpu: &mut Gpu) -> Result<Option<Vec<&'static str>>> {
        let Some(live) = &mut self.live else {
            return Ok(None);
        };
        let Some(changes) = live.watcher.poll().transpose()? else {
            return Ok(None);
        };
        let names = changes
            .iter()
            .filter_map(|change| Some(all().nth(change.index)?.0))
            .collect();
        self.pipelines.replace(gpu, changes, &mut live.drawing)?;
        self.restart = true;
        Ok(Some(names))
    }
}

fn all() -> impl Iterator<Item = (&'static str, Stage)> {
    COMPUTE.iter().map(|pass| (*pass, Stage::Compute)).chain(DRAWING)
}

fn compiler_for(folder: &Path) -> Result<Compiler> {
    Compiler::new(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."), folder)
}

pub(super) fn shader_compiler() -> Result<Compiler> {
    compiler_for(&Renderer::shader_folder())
}

fn load(store: &AssetStore) -> Result<Vec<Vec<u32>>> {
    let name = |pass: &str| format!("shaders/{pass}");
    let jobs: Vec<_> = all().collect();
    if store.is_pack() {
        let load =
            |(pass, _): &(&str, Stage)| Ok(bytemuck::pod_collect_to_vec(&store.embedded(&name(pass))?));
        return jobs.iter().map(load).collect();
    }
    let shaders = shader_compiler()?.compile_all(&jobs)?;
    for ((pass, _), code) in jobs.iter().zip(&shaders) {
        store.embed(&name(pass), bytemuck::cast_slice(code).to_vec());
    }
    Ok(shaders)
}
