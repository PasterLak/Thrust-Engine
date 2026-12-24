use std::path::PathBuf;
use thrust_asset::AssetStore;
use thrust_core::{Result, bytemuck};
use thrust_gpu::{Format, Gpu, MeshPipeline, PipelineId};
use thrust_shader::{Compiler, Stage};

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
}

const COMPUTE: [&str; 28] = [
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
];
const DRAWING: [(&str, Stage); 2] = [
    ("cluster_mesh", Stage::Mesh),
    ("cluster_fragment", Stage::Fragment),
];

pub(super) struct Pipelines {
    compute: Vec<PipelineId>,
    pub clusters: Option<[PipelineId; 2]>,
}

impl Pipelines {
    pub fn new(gpu: &mut Gpu, store: &AssetStore, studio: bool) -> Result<Self> {
        let mut shaders = load(store)?;
        let drawing = shaders.split_off(COMPUTE.len());
        let constants = [u32::from(studio), u32::from(cfg!(not(windows)))];
        let compute = gpu.create_pipelines(&shaders, &constants)?;
        let supported = gpu.caps().mesh_shaders;
        let mut create = |cutout: u32| {
            gpu.create_mesh_pipeline(&MeshPipeline {
                mesh: &drawing[0],
                fragment: &drawing[1],
                color: Format::R32Uint,
                depth: Format::Depth32Float,
                constants: &[constants[0], constants[1], cutout],
            })
        };
        let clusters = if supported {
            Some([create(0)?, create(1)?])
        } else {
            None
        };
        Ok(Self { compute, clusters })
    }

    pub fn compute(&self, shader: Shader) -> PipelineId {
        self.compute[shader as usize]
    }
}

pub(super) fn shader_compiler() -> Result<Compiler> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Compiler::new(&root.join("../.."), &root.join("shaders"))
}

fn load(store: &AssetStore) -> Result<Vec<Vec<u32>>> {
    let name = |pass: &str| format!("shaders/{pass}");
    let compute = COMPUTE.iter().map(|pass| (*pass, Stage::Compute));
    let jobs: Vec<_> = compute.chain(DRAWING).collect();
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
