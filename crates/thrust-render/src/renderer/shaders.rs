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
    Panes,
    Share,
    Ripples,
    Bloom,
    Dilate,
}

const COMPUTE: [&str; 38] = [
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
    "view_panes",
    "share",
    "ripples",
    "bloom",
    "dilate",
];
const DRAWING: [(&str, Stage); 8] = [
    ("cluster_mesh", Stage::Mesh),
    ("cluster_fragment", Stage::Fragment),
    ("particle_mesh", Stage::Mesh),
    ("particle_fragment", Stage::Fragment),
    ("line_mesh", Stage::Mesh),
    ("line_fragment", Stage::Fragment),
    ("sheet_mesh", Stage::Mesh),
    ("sheet_fragment", Stage::Fragment),
];

pub(super) const PIPELINE_FILE: &str = "pipelines.bin";
const FLAT_CODES: usize = 4;

const ON_DEMAND: [Shader; 2] = [Shader::Path, Shader::PathFilter];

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
    compute: Vec<PipelineId>,
    asleep: Vec<(usize, Vec<u32>)>,
    pub clusters: Option<[PipelineId; 2]>,
    pub particles: Option<PipelineId>,
    flat: [FlatPipeline; 2],
    constants: [u32; 2],
}

fn drawing<'a>(codes: &'a [Vec<u32>], constants: &'a [u32; 3]) -> MeshPipeline<'a> {
    MeshPipeline {
        mesh: &codes[0],
        fragment: &codes[1],
        color: Format::R32Uint,
        keeps_alpha: false,
        depth: Some(Format::Depth32Float),
        constants,
    }
}

fn floating<'a>(codes: &'a [Vec<u32>], constants: &'a [u32; 2]) -> MeshPipeline<'a> {
    MeshPipeline {
        mesh: &codes[2],
        fragment: &codes[3],
        color: Format::Rgba16Float,
        keeps_alpha: false,
        depth: None,
        constants,
    }
}

pub(super) fn keep_pipelines(gpu: &mut Gpu) {
    let _ = gpu.keep_pipelines();
}

impl FlatPipeline {
    fn desc<'a>(&'a self, color: Format, constants: &'a [u32; 2]) -> MeshPipeline<'a> {
        MeshPipeline {
            mesh: &self.codes[0],
            fragment: &self.codes[1],
            color,
            keeps_alpha: true,
            depth: None,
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
        let desc = flat.desc(color, &self.constants);
        let id = match flat.made {
            Some((_, made)) if made == color => return Ok(()),
            Some((id, _)) => {
                gpu.replace_mesh_pipeline(id, &desc)?;
                id
            }
            None => gpu.create_mesh_pipeline(&desc)?,
        };
        flat.made = Some((id, color));
        keep_pipelines(gpu);
        Ok(())
    }

    pub fn new(gpu: &mut Gpu, store: &AssetStore, studio: bool) -> Result<Self> {
        let mut shaders = load(store)?;
        let mut codes = shaders.split_off(COMPUTE.len());
        let sheet = codes.split_off(FLAT_CODES + 2);
        let flat = [codes.split_off(FLAT_CODES), sheet].map(|codes| FlatPipeline { codes, made: None });
        let constants = [u32::from(studio), u32::from(cfg!(not(windows)))];
        let asleep: Vec<_> = ON_DEMAND
            .iter()
            .map(|shader| *shader as usize)
            .map(|index| (index, std::mem::take(&mut shaders[index])))
            .collect();
        shaders.retain(|code| !code.is_empty());
        let mut compute = gpu.create_pipelines(&shaders, &constants)?;
        for (index, _) in &asleep {
            compute.insert(*index, compute[0]);
        }
        let caps = gpu.caps();
        let [studio, parked] = constants;
        let mut create = |cutout| gpu.create_mesh_pipeline(&drawing(&codes, &[studio, parked, cutout]));
        let clusters = if caps.mesh_clusters {
            Some([create(0)?, create(1)?])
        } else {
            None
        };
        let particles = if caps.mesh_shaders {
            Some(gpu.create_mesh_pipeline(&floating(&codes, &constants))?)
        } else {
            None
        };
        Ok(Self {
            compute,
            asleep,
            clusters,
            particles,
            flat,
            constants,
        })
    }

    pub fn wake(&mut self, gpu: &mut Gpu) -> Result<()> {
        if self.asleep.is_empty() {
            return Ok(());
        }
        let (indices, shaders): (Vec<_>, Vec<_>) = std::mem::take(&mut self.asleep).into_iter().unzip();
        let created = gpu.create_pipelines(&shaders, &self.constants)?;
        for (index, id) in indices.into_iter().zip(created) {
            self.compute[index] = id;
        }
        keep_pipelines(gpu);
        Ok(())
    }

    fn replace(
        &mut self,
        gpu: &mut Gpu,
        mut changes: Vec<ChangedShader>,
        codes: &mut [Vec<u32>],
    ) -> Result<()> {
        for (index, code) in &mut self.asleep {
            if let Some(place) = changes.iter().position(|change| change.index == *index) {
                *code = changes.swap_remove(place).code;
            }
        }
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
            let index = change.index - COMPUTE.len();
            match index.checked_sub(FLAT_CODES) {
                Some(index) => self.flat[index / 2].codes[index % 2] = change.code,
                None => codes[index] = change.code,
            }
        }
        for flat in &self.flat {
            if let Some((id, color)) = flat.made {
                gpu.replace_mesh_pipeline(id, &flat.desc(color, &self.constants))?;
            }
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

    pub fn pack_shaders(store: &AssetStore) -> Result<()> {
        load(store).map(drop)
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
