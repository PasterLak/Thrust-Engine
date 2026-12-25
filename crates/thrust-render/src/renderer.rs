mod bake;
mod direct;
mod effects;
mod framing;
mod output;
mod pace;
mod passes;
mod projection;
mod raster;
mod record;
mod reservoirs;
mod shaders;
mod surface;
mod vendor;

use crate::crowd::Crowd;
use crate::frame::FrameData;
use crate::loading::{STALE_FRAMES, Scene, grouped};
use crate::quads::Quads;
use crate::resolution::ResolutionScaler;
use crate::ruts::Ruts;
use crate::scene::{MaterialFlags, SceneDesc, SceneStats};
use crate::settings::{Settings, Upscaler};
use crate::shadows::Shadows;
use crate::shroud::{Shroud, ShroudDesc};
use crate::sprites::Sprites;
use crate::studio::Studio;
use crate::sun::Environment;
use crate::targets::Targets;
use crate::tracks::{Footprint, Splash};
use crate::volumes::{VolumeEmitter, Volumes};
use effects::{PATH_PASS, PathTracer};
use pace::{SeaPace, SkyPace};
use record::Work;
use reservoirs::Reservoirs;
use shaders::{LiveShaders, Pipelines, Shader};
use std::sync::Arc;
use std::time::Instant;
use thrust_asset::{AssetStore, Vertex};
use thrust_core::bytemuck::{self, bytes_of};
use thrust_core::math::{Affine3A, Vec3};
use thrust_core::{Error, Result};
use thrust_gpu::{BufferId, BufferKind, Commands, Gpu, PassTiming};
use thrust_graph::Graph;

const LIGHT_LIMIT: usize = 64;
const FRAME_COPIES: usize = 2;
const SHADOW_RANGE: [f32; 2] = [0.0, 300.0];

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
    pipelines: Pipelines,
    live: Option<LiveShaders>,
    graph: Graph<Work>,
    volumes: Volumes,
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
    roll: f32,
    flash: f32,
    sky_pace: SkyPace,
    sea_pace: SeaPace,
    reservoirs: Option<Reservoirs>,
    paths: PathTracer,
    focus: f32,
    studio: Option<Studio>,
    shroud: Option<Shroud>,
    sprites: Option<Sprites>,
    ruts: Option<Ruts>,
    quads: Option<Quads>,
    shadows: Option<Shadows>,
    shadow_range: [f32; 2],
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
        let pipelines = Pipelines::new(gpu, store, studio.is_some())?;
        Self::assemble(gpu, config, pipelines, studio)
    }

    pub fn prepare(
        gpu: &mut Gpu,
        config: &RendererConfig,
        store: &Arc<AssetStore>,
        features: MaterialFlags,
    ) -> Result<Self> {
        let pipelines = Pipelines::prepare(gpu, store, features)?;
        Self::assemble(gpu, config, pipelines, None)
    }

    fn assemble(
        gpu: &mut Gpu,
        config: &RendererConfig,
        pipelines: Pipelines,
        studio: Option<Studio>,
    ) -> Result<Self> {
        let mut graph = Graph::default();
        let size = size_of::<FrameData>() as u64;
        Ok(Self {
            pipelines,
            live: None,
            targets: Targets::new(gpu, &mut graph, config.output)?,
            graph,
            volumes: Volumes::new(gpu)?,
            constants: [
                gpu.create_buffer(size, BufferKind::Shared)?,
                gpu.create_buffer(size, BufferKind::Shared)?,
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
            roll: 0.0,
            flash: 0.0,
            sky_pace: SkyPace::default(),
            sea_pace: SeaPace::default(),
            reservoirs: None,
            paths: PathTracer::default(),
            focus: 0.0,
            studio,
            shroud: None,
            sprites: None,
            ruts: None,
            quads: None,
            shadows: None,
            shadow_range: SHADOW_RANGE,
        })
    }

    pub fn load_scene(
        &mut self,
        gpu: &mut Gpu,
        desc: &SceneDesc,
        store: &Arc<AssetStore>,
    ) -> Result<SceneStats> {
        let needs = MaterialFlags::needs(desc);
        if !self.pipelines.features().contains(needs) {
            return Err(Error::new(
                "render.features",
                format!("the scene needs {needs:?}, more than the renderer was prepared for"),
            ));
        }
        if let Some(old) = self.scene.take() {
            self.graph.forget();
            old.release(gpu)?;
        }
        let studio = self.studio.is_some();
        let (mut scene, group) = grouped(gpu, |gpu| Scene::new(gpu, desc, store, studio))?;
        scene.group = group;
        if scene.windowed {
            self.pipelines.ensure(gpu, Shader::Windows)?;
        }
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
        let index = poses
            .binary_search_by_key(&(mesh, part), |pose| (pose.mesh, pose.part))
            .ok()?;
        let pose = &mut poses[index];
        pose.stale = STALE_FRAMES;
        Some(&mut pose.vertices)
    }

    pub fn guide(&mut self, instance: usize, transform: Option<Affine3A>) {
        if let Some(scene) = &mut self.scene {
            scene.guides.place(instance, transform);
        }
    }

    pub fn crowd(&mut self) -> Option<Crowd<'_>> {
        self.scene.as_mut().map(|scene| scene.guides.crowd())
    }

    pub fn tint(&mut self, instance: usize, tint: [u8; 4]) {
        if let Some(scene) = &mut self.scene {
            scene.placement.tint(instance, tint);
        }
    }

    pub fn hide(&mut self, instance: usize) {
        if let Some(scene) = &mut self.scene {
            scene.placement.hide(instance);
        }
    }

    pub fn replace(&mut self, instance: usize, mesh: usize, transform: &Affine3A, tint: [u8; 4]) {
        if let Some(scene) = &mut self.scene
            && let Some(shape) = scene.guides.shape(mesh)
        {
            scene.placement.replace(instance, shape, transform, tint);
        }
    }

    pub fn recolor(&mut self, material: usize, color: [f32; 3]) {
        if let Some(scene) = &mut self.scene {
            scene.textures.recolor(material, color);
        }
    }

    pub fn set_shroud(&mut self, gpu: &mut Gpu, desc: Option<&ShroudDesc>) -> Result<()> {
        if let Some(old) = self.shroud.take() {
            old.release(gpu)?;
        }
        self.shroud = desc.map(|desc| Shroud::new(gpu, desc)).transpose()?;
        Ok(())
    }

    pub fn shade(&mut self, values: &[u8]) {
        if let Some(shroud) = &mut self.shroud {
            shroud.set(values);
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

    pub fn set_volumes(&mut self, emitters: &[VolumeEmitter]) {
        self.volumes.set(emitters);
    }

    pub fn set_studio(&mut self, studio: Studio) {
        if let Some(current) = &mut self.studio {
            *current = studio;
        }
    }

    pub fn roll(&mut self, radians: f32) {
        self.roll = radians;
    }

    pub fn flash(&mut self, share: f32) {
        self.flash = share;
    }

    pub fn settings(&self) -> Settings {
        self.settings
    }

    pub fn apply(&mut self, gpu: &mut Gpu, settings: Settings) -> Result<()> {
        if settings != self.settings {
            self.graph.forget();
        }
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
            scene.placement.upload(gpu)?;
            if let Some(tracks) = &mut scene.tracks {
                tracks.update(view.time);
                tracks.upload(gpu)?;
            }
        }
        if let Some(shroud) = &mut self.shroud {
            shroud.upload(gpu)?;
        }
        if let Some(quads) = &mut self.quads {
            quads.upload(gpu)?;
        }
        if let Some(sprites) = &mut self.sprites {
            sprites.upload(gpu)?;
        }
        if let Some(ruts) = &mut self.ruts {
            ruts.upload(gpu)?;
        }
        self.prepare_reservoirs(gpu)?;
        self.prepare_effects(gpu)?;
        if self.paths.wanted {
            self.pipelines.ensure(gpu, Shader::Path)?;
        }
        self.pace_sky(view);
        self.pace_sea(view);
        let mut data = self.frame_data(gpu, view, environment)?;
        if self.restart {
            data.reset = 1;
            self.restart = false;
        }
        self.apply_effects(gpu, &mut data)?;
        self.volumes.apply(gpu, &mut data)?;
        self.apply_direct(gpu, &mut data)?;
        let constants = self.constants[gpu.frame_slot()];
        gpu.write(constants, 0, bytes_of(&data))?;
        if let Some(scene) = &mut self.scene {
            scene.stir(gpu)?;
        }
        let address = gpu.address(constants)?;
        self.declare(&data, address);
        self.declare_quads(gpu, false)?;
        self.graph.prepare(gpu)?;
        let mut commands = gpu.begin_frame()?;
        if let Some(scene) = &mut self.scene {
            scene.textures.record(&mut commands)?;
            scene.placement.record(&mut commands, scene.instances)?;
        }
        self.graph.execute(&mut commands, |commands, name, work| {
            self.record(commands, name, work, &data)
        })?;
        if let Some(scene) = &mut self.scene {
            scene.textures.collect(&mut commands)?;
            scene.settle();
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
