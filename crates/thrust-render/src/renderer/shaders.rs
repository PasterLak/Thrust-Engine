use super::Renderer;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use thrust_asset::AssetStore;

use thrust_core::{Error, Fnv, Result, bytemuck};
use thrust_gpu::{Gpu, LaunchKind};
use thrust_scene::{ScreenEffect, SurfaceShader};
use thrust_shader::{Compiler, Frozen, ShaderWatcher, Stage};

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
    Soil,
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
    SmokeSolid,
    Smoke,
    ParticleStepPlain,
    ParticleGather,
    ParticleLamps,
    SunMark,
    SunPages,
    SunCasters,
    Bounce,
}

pub(super) const COMPUTE: [&str; 67] = [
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
    "soil",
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
    "smoke_solid",
    "smoke",
    "particle_step_plain",
    "particle_gather",
    "particle_lamps",
    "sun_mark",
    "sun_pages",
    "sun_casters",
    "bounce",
];
pub(super) const DRAWING: [(&str, Stage); 20] = [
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
    ("particle_vertex", Stage::Vertex),
    ("particle_fragment", Stage::Fragment),
    ("lamp_mesh", Stage::Mesh),
    ("lamp_fragment", Stage::Fragment),
    ("sun_mesh", Stage::Mesh),
    ("sun_clear", Stage::Mesh),
    ("line_vertex", Stage::Vertex),
    ("line_fragment", Stage::Fragment),
    ("sheet_vertex", Stage::Vertex),
    ("sheet_fragment", Stage::Fragment),
];

const OWN: &str = "shaders/own_surfaces";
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
        let own = self.pipelines.own.as_deref();
        let frozen = frozen(&self.pipelines.constants());
        let drawing = shader_compiler(own)?
            .with_frozen(frozen.clone())
            .compile_all(&DRAWING)?;
        let compiler = compiler_for(folder, own)?.with_frozen(frozen);
        let watcher = compiler.watch(&Self::shader_folder(), all().collect())?;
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

fn compiler_for(folder: &Path, own: Option<&str>) -> Result<Compiler> {
    let compiler = Compiler::new(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."), folder)?;
    match own {
        Some(own) => compiler.with_addition("THRUST_DRESSED", "own_surfaces.slang", own),
        None => Ok(compiler),
    }
}

pub(super) fn own_surfaces(shaders: &[SurfaceShader]) -> Option<String> {
    if shaders.is_empty() {
        return None;
    }
    let mut text = String::new();
    let mut cases = String::new();
    for (index, shader) in shaders.iter().enumerate() {
        let (name, source) = (shader.name.replace(['"', '\\', '\n'], "_"), &shader.source);
        let _ = write!(
            text,
            "namespace look{index} {{\n#line 1 \"{name}\"\n{source}\n}}\n"
        );
        let _ = writeln!(
            cases,
            "    case {index}: look{index}::dressSurface(dress); break;"
        );
    }
    let _ = write!(
        text,
        "#line 1 \"own_surfaces.slang\"\nvoid dressAny(uint index, inout Dress dress) {{\n    switch (index) {{\n{cases}    default: break;\n    }}\n}}\n"
    );
    Some(text)
}

pub(super) fn shader_compiler(own: Option<&str>) -> Result<Compiler> {
    compiler_for(&Renderer::shader_folder(), own)
}

pub(super) fn screen_effect(store: &AssetStore, effect: &ScreenEffect) -> Result<Vec<u32>> {
    let mark = Fnv::default().write(effect.source.as_bytes()).finish();
    let name = format!("shaders/effect-{mark:016x}");
    if store.is_pack() {
        return Ok(bytemuck::pod_collect_to_vec(&store.embedded(&name)?));
    }
    let title = effect.name.replace(['"', '\\', '\n'], "_");
    let text = format!("#line 1 \"{title}\"\n{}\n", effect.source);
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let compiler = Compiler::new(&root, &Renderer::shader_folder())?;
    let compiler = compiler.with_addition("THRUST_EFFECT", "own_effect.slang", &text)?;
    let code = compiler.compile("screen_effect", Stage::Compute)?;
    store.embed(&name, bytemuck::cast_slice(&code).to_vec());
    Ok(code)
}

fn frozen(constants: &[u32; 7]) -> Frozen {
    Frozen::new([0, 3, 4, 5].map(|id| (id, constants[id as usize])))
}

pub(super) fn load(store: &AssetStore, own: Option<&str>, constants: &[u32; 7]) -> Result<Vec<Vec<u32>>> {
    let frozen = frozen(constants);
    let mark = frozen.mark();
    let name = |pass: &str| format!("shaders/{mark:016x}/{pass}");
    let jobs: Vec<_> = all().collect();
    if store.is_pack() {
        if own.is_some_and(|own| store.embedded(OWN).ok().as_deref() != Some(own.as_bytes())) {
            let text = "the pack was made with other surface shaders";
            return Err(Error::new("render.shader", text));
        }
        let load = |(pass, _): &(&str, Stage)| {
            let found = store.embedded(&name(pass));
            let found = found.or_else(|_| store.embedded(&format!("shaders/{pass}")));
            let missing = |_| Error::new("render.shader", "the pack was made for other material flags");
            Ok(bytemuck::pod_collect_to_vec(&found.map_err(missing)?))
        };
        return jobs.iter().map(load).collect();
    }
    let compiler = shader_compiler(own)?.with_frozen(frozen);
    let shaders = compiler.compile_all(&jobs)?;
    if let Some(own) = own {
        store.embed(OWN, own.as_bytes().to_vec());
    }
    for ((pass, _), code) in jobs.iter().zip(&shaders) {
        store.embed(&name(pass), bytemuck::cast_slice(code).to_vec());
    }
    Ok(shaders)
}

pub(super) fn launched_path(
    store: &AssetStore,
    own: Option<&str>,
    constants: &[u32; 7],
    kind: LaunchKind,
) -> Result<Vec<u32>> {
    let pass = match kind {
        LaunchKind::Plain => "path_launched",
        LaunchKind::Sorted => "path_sorted",
    };
    let frozen = frozen(constants);
    let name = format!("shaders/{:016x}/{pass}", frozen.mark());
    if store.is_pack() {
        return Ok(bytemuck::pod_collect_to_vec(&store.embedded(&name)?));
    }
    let code = shader_compiler(own)?
        .with_frozen(frozen)
        .compile(pass, Stage::Launch)?;
    store.embed(&name, bytemuck::cast_slice(&code).to_vec());
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_surfaces_are_kept_apart_and_called_by_their_number() {
        assert_eq!(own_surfaces(&[]), None);
        let shaders = [SurfaceShader::new("a\"b", "A"), SurfaceShader::new("c", "B")];
        let text = own_surfaces(&shaders).unwrap();
        assert!(text.contains("namespace look0 {\n#line 1 \"a_b\"\nA\n}"));
        assert!(text.contains("case 1: look1::dressSurface(dress); break;"));
    }
}
