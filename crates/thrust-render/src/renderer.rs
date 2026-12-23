mod bake;
mod effects;
mod framing;
mod passes;
mod projection;
mod reservoirs;
mod vendor;

use crate::canvas::Canvas;
use crate::frame::FrameData;
use crate::loading::Scene;
use crate::resolution::ResolutionScaler;
use crate::scene::{MaterialFlags, SceneDesc, SceneStats};
use crate::settings::{Settings, Upscaler};
use crate::studio::Studio;
use crate::sun::Environment;
use crate::targets::Targets;
use crate::tracks::{Footprint, Splash};
use effects::{PATH_PASS, PathTracer};

use reservoirs::Reservoirs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use thrust_asset::{AssetStore, Vertex};
use thrust_core::bytemuck::{self, bytes_of};
use thrust_core::math::{Affine3A, Vec3};
use thrust_core::{Error, Result};
use thrust_gpu::{BufferId, BufferKind, Commands, Gpu, ImageId, PassTiming, PipelineId};
use thrust_shader::Compiler;

const PASSES: [&str; 26] = [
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
];
const MAX_PASS_IMAGES: usize = 12;
const LIGHT_LIMIT: usize = 64;
const FRAME_COPIES: usize = 2;

pub struct RendererConfig {
    pub output: [u32; 2],
    pub target_milliseconds: f32,
    pub fixed_scale: Option<f32>,
}

#[derive(Clone, Copy)]
pub struct View {
    pub eye: Vec3,
    pub forward: Vec3,
    pub vertical_fov: f32,
    pub time: f32,
    pub delta: f32,
    pub reset: bool,
    pub debug: u32,
}

pub struct FrameStats<'a> {
    pub passes: &'a [PassTiming],
    pub gpu_milliseconds: f32,
    pub wait_milliseconds: f32,
    pub internal: [u32; 2],
    pub texture_bytes: u64,
}

pub struct Renderer {
    pipelines: Vec<PipelineId>,
    targets: Targets,
    constants: [BufferId; FRAME_COPIES],
    exposure: BufferId,
    scene: Option<Scene>,
    scaler: ResolutionScaler,
    output: [u32; 2],
    previous: Option<FrameData>,
    index: u32,
    timings: Vec<PassTiming>,
    gpu_milliseconds: f32,
    wait_milliseconds: f32,
    internal: [u32; 2],
    settings: Settings,
    dlss_size: Option<[u32; 2]>,
    neural_size: Option<[u32; 2]>,
    overlay: Option<([BufferId; FRAME_COPIES], [u32; 2])>,
    overlay_visible: bool,
    restart: bool,
    reservoirs: Option<Reservoirs>,
    paths: PathTracer,
    focus: f32,
    studio: Option<Studio>,
}

impl Renderer {
    pub fn new(gpu: &mut Gpu, config: &RendererConfig, store: &AssetStore) -> Result<Self> {
        Self::build(gpu, config, store, None)
    }

    pub fn for_studio(
        gpu: &mut Gpu,
        config: &RendererConfig,
        store: &AssetStore,
        studio: Studio,
    ) -> Result<Self> {
        Self::build(gpu, config, store, Some(studio))
    }

    fn build(
        gpu: &mut Gpu,
        config: &RendererConfig,
        store: &AssetStore,
        studio: Option<Studio>,
    ) -> Result<Self> {
        let pipelines = gpu.create_pipelines(&load_shaders(store)?, &[u32::from(studio.is_some())])?;
        let size = size_of::<FrameData>() as u64;
        Ok(Self {
            pipelines,
            targets: Targets::new(gpu, config.output)?,
            constants: [
                gpu.create_buffer(size, BufferKind::Upload)?,
                gpu.create_buffer(size, BufferKind::Upload)?,
            ],
            exposure: gpu
                .create_buffer_with(bytemuck::cast_slice(&[[1.0f32, 0.0, 0.0, 0.0]; LIGHT_LIMIT + 2]))?,
            scene: None,
            scaler: ResolutionScaler::new(config.target_milliseconds, config.fixed_scale),
            output: config.output,
            previous: None,
            index: 0,
            timings: Vec::with_capacity(32),
            gpu_milliseconds: 0.0,
            wait_milliseconds: 0.0,
            internal: [0; 2],
            settings: Settings {
                scale: config.fixed_scale,
                ..Settings::default()
            },
            dlss_size: None,
            neural_size: None,
            overlay: None,
            overlay_visible: false,
            restart: false,
            reservoirs: None,
            paths: PathTracer::default(),
            focus: 0.0,
            studio,
        })
    }

    pub fn load_scene(
        &mut self,
        gpu: &mut Gpu,
        desc: &SceneDesc,
        store: &Arc<AssetStore>,
    ) -> Result<SceneStats> {
        let scene = Scene::new(gpu, desc, store)?;
        let stats = scene.stats;
        if desc
            .materials
            .iter()
            .any(|material| material.flags.contains(MaterialFlags::SEA))
        {
            self.targets.ensure_sea(gpu)?;
        }
        self.scene = Some(scene);
        self.previous = None;
        Ok(stats)
    }

    pub fn pose(&mut self, mesh: usize, part: usize) -> Option<&mut [Vertex]> {
        let poses = &mut self.scene.as_mut()?.poses;
        let pose = poses
            .iter_mut()
            .find(|pose| pose.mesh == mesh && pose.part == part)?;
        Some(&mut pose.vertices)
    }

    pub fn guide(&mut self, instance: usize, transform: Option<Affine3A>) {
        if let Some(scene) = &mut self.scene {
            scene.guides.place(instance, transform);
        }
    }

    pub fn tread(&mut self, print: Footprint) {
        let time = self.previous.map_or(0.0, |frame| frame.time);
        if let Some(tracks) = self.scene.as_mut().and_then(|scene| scene.tracks.as_mut()) {
            tracks.tread(print, time);
        }
    }

    pub fn splash(&mut self, splash: Splash) {
        let time = self.previous.map_or(0.0, |frame| frame.time);
        if let Some(tracks) = self.scene.as_mut().and_then(|scene| scene.tracks.as_mut()) {
            tracks.splash(splash, time);
        }
    }

    pub fn stand(&mut self, place: Option<Vec3>) {
        if let Some(tracks) = self.scene.as_mut().and_then(|scene| scene.tracks.as_mut()) {
            tracks.stand(place);
        }
    }

    pub fn set_studio(&mut self, studio: Studio) {
        if let Some(current) = &mut self.studio {
            *current = studio;
        }
    }

    pub fn textures_settled(&self) -> bool {
        self.scene.as_ref().is_some_and(|scene| scene.textures.settled())
    }

    pub fn screen(&self) -> ImageId {
        self.targets
            .wide_screen
            .filter(|_| self.settings.paper_white.is_some())
            .unwrap_or(self.targets.screen)
    }

    pub fn stats(&self) -> FrameStats<'_> {
        FrameStats {
            passes: &self.timings,
            gpu_milliseconds: self.gpu_milliseconds,
            wait_milliseconds: self.wait_milliseconds,
            internal: self.internal,
            texture_bytes: self
                .scene
                .as_ref()
                .map_or(0, |scene| scene.textures.resident_bytes()),
        }
    }

    pub fn settings(&self) -> Settings {
        self.settings
    }

    pub fn apply(&mut self, gpu: &mut Gpu, settings: Settings) -> Result<()> {
        let wide = settings.paper_white.is_some() != self.settings.paper_white.is_some();
        self.apply_upscaling(gpu, settings)?;
        if wide && !self.switch_range(gpu)? {
            self.settings.paper_white = None;
            return Err(Error::new(
                "render.hdr",
                "HDR is off in Windows or the display does not offer it",
            ));
        }
        Ok(())
    }

    fn apply_upscaling(&mut self, gpu: &mut Gpu, settings: Settings) -> Result<()> {
        let switched = settings.upscaler != self.settings.upscaler
            || settings.ray_reconstruction != self.settings.ray_reconstruction;
        if settings.scale != self.settings.scale {
            self.scaler.set_fixed(settings.scale);
        }
        let neural = settings.neural != self.settings.neural;
        self.settings = settings;
        if neural {
            self.neural_size = None;
            self.restart = true;
            if let Some(scale) = settings.neural
                && let Err(error) = self.start_neural(gpu, scale)
            {
                self.settings.neural = None;
                return Err(error);
            }
        }
        if !switched {
            return Ok(());
        }
        self.restart = true;
        self.dlss_size = None;
        let outcome = self.start_upscaler(gpu);
        if outcome.is_err() && self.dlss_size.is_none() {
            self.settings.upscaler = Upscaler::BuiltIn;
        }
        outcome
    }

    fn internal_size(&self) -> [u32; 2] {
        self.dlss_size.unwrap_or_else(|| self.scaler.size(self.output))
    }

    fn reconstructing(&self) -> bool {
        self.settings.ray_reconstruction && self.dlss_size.is_some()
    }

    pub fn show_overlay(&mut self, gpu: &mut Gpu, canvas: Option<&Canvas>) -> Result<()> {
        self.overlay_visible = canvas.is_some();
        let Some(canvas) = canvas else { return Ok(()) };
        let bytes = bytemuck::cast_slice(&canvas.pixels);
        let (buffers, _) = match self.overlay {
            Some(overlay) if overlay.1 == canvas.size => overlay,
            _ => {
                let size = bytes.len() as u64;
                let buffers = [
                    gpu.create_buffer(size, BufferKind::Upload)?,
                    gpu.create_buffer(size, BufferKind::Upload)?,
                ];
                (buffers, canvas.size)
            }
        };
        for buffer in buffers {
            gpu.write(buffer, 0, bytes)?;
        }
        self.overlay = Some((buffers, canvas.size));
        Ok(())
    }

    pub fn render<'a>(
        &mut self,
        gpu: &'a mut Gpu,
        view: &View,
        environment: &Environment,
    ) -> Result<Commands<'a>> {
        let start = Instant::now();
        gpu.wait_frame(&mut self.timings)?;
        self.wait_milliseconds = start.elapsed().as_secs_f32() * 1000.0;
        self.gpu_milliseconds = self
            .timings
            .iter()
            .filter(|pass| pass.name != PATH_PASS)
            .map(|pass| pass.milliseconds)
            .sum();
        self.scaler.update(self.gpu_milliseconds);
        if let Some(scene) = &mut self.scene {
            scene.textures.set_budget(gpu, self.settings.texture_budget);
            scene.textures.prepare(gpu)?;
            scene.guides.upload(gpu)?;
            if let Some(tracks) = &mut scene.tracks {
                tracks.update(view.time);
                tracks.upload(gpu)?;
            }
        }
        self.prepare_reservoirs(gpu)?;
        self.prepare_effects(gpu)?;
        let mut data = self.frame_data(gpu, view, environment)?;
        if self.restart {
            data.reset = 1;
            self.restart = false;
        }
        self.apply_effects(gpu, &mut data)?;
        let constants = self.constants[gpu.frame_slot()];
        gpu.write(constants, 0, bytes_of(&data))?;
        for pose in self.scene.iter().flat_map(|scene| &scene.poses) {
            gpu.write(
                pose.buffers[gpu.frame_slot()],
                0,
                bytemuck::cast_slice(&pose.vertices),
            )?;
        }
        let address = gpu.address(constants)?;
        let mut commands = gpu.begin_frame()?;
        if let Some(scene) = &mut self.scene {
            scene.textures.record(&mut commands)?;
        }
        self.record(&mut commands, &data, address)?;
        if let Some(scene) = &mut self.scene {
            scene.textures.collect(&mut commands)?;
        }
        self.internal = data.size;
        if let Some(reservoirs) = &mut self.reservoirs {
            reservoirs.fresh = false;
        }
        self.previous = Some(data);
        self.index = self.index.wrapping_add(1);
        Ok(commands)
    }
}

fn shader_compiler() -> Result<Compiler> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Compiler::new(&root.join("../.."), &root.join("shaders"))
}

fn load_shaders(store: &AssetStore) -> Result<Vec<Vec<u32>>> {
    let name = |pass: &str| format!("shaders/{pass}");
    if store.is_pack() {
        let load = |pass: &&str| Ok(bytemuck::pod_collect_to_vec(&store.embedded(&name(pass))?));
        return PASSES.iter().map(load).collect();
    }
    let shaders = shader_compiler()?.compile_all(&PASSES)?;
    for (pass, code) in PASSES.iter().zip(&shaders) {
        store.embed(&name(pass), bytemuck::cast_slice(code).to_vec());
    }
    Ok(shaders)
}
