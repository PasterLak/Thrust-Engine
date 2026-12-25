use super::Renderer;
use std::path::{Path, PathBuf};
use thrust_asset::AssetStore;
use thrust_core::{Result, bytemuck};
use thrust_gpu::Gpu;
use thrust_shader::{Compiler, ShaderWatcher, Stage};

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
    Shift,
    InteriorGbuffer,
    InteriorLighting,
    InteriorCompose,
    InteriorShade,
    LampCasters,
    Keep,
    Flow,
    Between,
}

pub(super) const COMPUTE: [&str; 57] = [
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
    "gather_shared",
    "lighting_shared",
    "gather_filter",
    "lighting_plain",
    "casters",
    "shade",
    "shelter_plain",
    "fog_plain",
    "shade_plain",
    "smooth",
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
    "shift",
    "interior_gbuffer",
    "interior_lighting",
    "interior_compose",
    "interior_shade",
    "lamp_casters",
    "keep",
    "flow",
    "between",
];
pub(super) const DRAWING: [(&str, Stage); 18] = [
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
    ("particle_mesh", Stage::Mesh),
    ("particle_fragment", Stage::Fragment),
    ("lamp_mesh", Stage::Mesh),
    ("lamp_fragment", Stage::Fragment),
    ("line_mesh", Stage::Mesh),
    ("line_fragment", Stage::Fragment),
    ("sheet_mesh", Stage::Mesh),
    ("sheet_fragment", Stage::Fragment),
];

pub(super) const PIPELINE_FILE: &str = "pipelines.bin";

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

pub(super) fn load(store: &AssetStore) -> Result<Vec<Vec<u32>>> {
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
