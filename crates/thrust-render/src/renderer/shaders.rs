use super::Renderer;
use std::path::{Path, PathBuf};
use thrust_asset::AssetStore;
use thrust_core::{Result, bytemuck};
use thrust_gpu::{Format, Gpu, MeshPipeline, PipelineId};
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
    Skin,
    ParticleSpawn,
    ParticleStep,
    Glass,
    Boards,
}

const COMPUTE: [&str; 33] = [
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
    "skin",
    "particle_spawn",
    "particle_step",
    "glass",
    "boards",
];
const DRAWING: [(&str, Stage); 4] = [
    ("cluster_mesh", Stage::Mesh),
    ("cluster_fragment", Stage::Fragment),
    ("particle_mesh", Stage::Mesh),
    ("particle_fragment", Stage::Fragment),
];

pub(super) struct Pipelines {
    compute: Vec<PipelineId>,
    pub clusters: Option<[PipelineId; 2]>,
    pub particles: Option<PipelineId>,
    constants: [u32; 2],
}

fn drawing<'a>(codes: &'a [Vec<u32>], constants: &'a [u32; 3]) -> MeshPipeline<'a> {
    MeshPipeline {
        mesh: &codes[0],
        fragment: &codes[1],
        color: Format::R32Uint,
        depth: Some(Format::Depth32Float),
        constants,
    }
}

fn floating<'a>(codes: &'a [Vec<u32>], constants: &'a [u32; 2]) -> MeshPipeline<'a> {
    MeshPipeline {
        mesh: &codes[2],
        fragment: &codes[3],
        color: Format::Rgba16Float,
        depth: None,
        constants,
    }
}

impl Pipelines {
    pub fn new(gpu: &mut Gpu, store: &AssetStore, studio: bool) -> Result<Self> {
        let mut shaders = load(store)?;
        let codes = shaders.split_off(COMPUTE.len());
        let constants = [u32::from(studio), u32::from(cfg!(not(windows)))];
        let compute = gpu.create_pipelines(&shaders, &constants)?;
        let supported = gpu.caps().mesh_shaders;
        let [studio, parked] = constants;
        let mut create = |cutout| gpu.create_mesh_pipeline(&drawing(&codes, &[studio, parked, cutout]));
        let clusters = if supported {
            Some([create(0)?, create(1)?])
        } else {
            None
        };
        let particles = if supported {
            Some(gpu.create_mesh_pipeline(&floating(&codes, &constants))?)
        } else {
            None
        };
        Ok(Self {
            compute,
            clusters,
            particles,
            constants,
        })
    }

    fn replace(&self, gpu: &mut Gpu, changes: Vec<ChangedShader>, codes: &mut [Vec<u32>]) -> Result<()> {
        let (computed, drawn): (Vec<_>, Vec<_>) = changes
            .into_iter()
            .partition(|change| change.index < COMPUTE.len());
        if !computed.is_empty() {
            let ids: Vec<_> = computed.iter().map(|change| self.compute[change.index]).collect();
            let shaders: Vec<_> = computed.into_iter().map(|change| change.code).collect();
            gpu.replace_pipelines(&ids, &shaders, &self.constants)?;
        }
        if drawn.is_empty() {
            return Ok(());
        }
        for change in drawn {
            codes[change.index - COMPUTE.len()] = change.code;
        }
        if let Some(id) = self.particles {
            gpu.replace_mesh_pipeline(id, &floating(codes, &self.constants))?;
        }
        let [studio, parked] = self.constants;
        for (cutout, id) in self.clusters.iter().flatten().enumerate() {
            gpu.replace_mesh_pipeline(*id, &drawing(codes, &[studio, parked, cutout as u32]))?;
        }
        Ok(())
    }

    pub fn compute(&self, shader: Shader) -> PipelineId {
        self.compute[shader as usize]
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
