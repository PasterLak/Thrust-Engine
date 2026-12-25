mod bake;
mod between;
mod drawn;
mod effects;
mod enlarging;
mod eyes;
mod framing;
mod inhabitants;
mod panes;
mod passes;
mod projection;
mod raster;
mod record;
mod reservoirs;
mod shaders;
mod surface;
mod vendor;

use crate::Studio;
use crate::backdrops::Shown;
use crate::boards::Boards;
use crate::frame::FrameData;
use crate::hidden::Hidden;
use crate::lines::Lines;
use crate::loading::Scene;
use crate::resolution::ResolutionScaler;
use crate::ripples::Ripples;
use crate::scene::{MaterialFlags, SceneDesc, SceneStats, View};
use crate::settings::{Settings, Upscaler};
use crate::sheet::Sheet;
use crate::skins::Actor;
use crate::sun::Environment;
use crate::targets::Targets;
use crate::volumes::{VolumeEmitter, Volumes};
use effects::{PATH_PASS, PathTracer};
use eyes::{Moment, SecondEye, first_exposure, unusable};

use record::Work;
use reservoirs::Reservoirs;
use shaders::{LiveShaders, PIPELINE_FILE, Pipelines, keep_pipelines};
use std::sync::Arc;
use std::time::Instant;
use thrust_asset::{AssetStore, Vertex};
use thrust_core::bytemuck::{self, Zeroable, bytes_of};
use thrust_core::math::Affine3A;
use thrust_core::{Error, Result};
use thrust_gpu::{BufferId, BufferKind, Commands, Gpu, ImageId, PassTiming, Scope};
use thrust_graph::Graph;

const LIGHT_LIMIT: usize = 64;
const FRAME_COPIES: usize = 2;

pub(crate) use eyes::Camera;
pub use panes::{Lens, MAX_PANES, Pane, Panes};
#[cfg(test)]
pub(crate) use projection::projection;
pub use thrust_scene::Eyes;

pub struct RendererConfig {
    pub output: [u32; 2],
    pub target_milliseconds: f32,
    pub fixed_scale: Option<f32>,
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
    scene_scope: Option<Scope>,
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
    second: Option<SecondEye>,
    panes: Vec<SecondEye>,
    composed: bool,
    watchers: [[f32; 4]; MAX_PANES - 1],
    corners: [Option<[u32; 2]>; MAX_PANES],
    headset: bool,
    boards: Boards,
    backdrop: Option<Shown>,
    lines: Lines,
    sheet: Sheet,
    sheet_records: Option<u64>,
    line_records: Option<u64>,
    hidden: Hidden,
    ripples: Option<Ripples>,
    between: Option<between::Between>,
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
        if !gpu.has_pipeline_cache() {
            gpu.load_pipeline_cache(&store.side_file(PIPELINE_FILE))?;
        }
        let pipelines = Pipelines::new(gpu, store, studio.is_some())?;
        keep_pipelines(gpu);
        let mut graph = Graph::default();
        let size = size_of::<FrameData>() as u64;
        Ok(Self {
            pipelines,
            live: None,
            targets: Targets::new(gpu, &mut graph, config.output)?,
            graph,
            volumes: Volumes::new(gpu)?,
            constants: [
                gpu.create_buffer(size, BufferKind::Upload)?,
                gpu.create_buffer(size, BufferKind::Upload)?,
            ],
            exposure: first_exposure(gpu)?,
            scene: None,
            scene_scope: None,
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
            second: None,
            panes: Vec::new(),
            composed: false,
            watchers: [[0.0; 4]; MAX_PANES - 1],
            corners: [None; MAX_PANES],
            headset: false,
            boards: Boards::new(gpu)?,
            backdrop: None,
            lines: Lines::default(),
            sheet: Sheet::default(),
            sheet_records: None,
            line_records: None,
            hidden: Hidden::default(),
            ripples: None,
            between: None,
        })
    }

    pub fn unload_scene(&mut self, gpu: &mut Gpu) -> Result<()> {
        if let Some(mut scene) = self.scene.take() {
            scene.textures.drop_all(gpu);
        }
        match self.scene_scope.take() {
            Some(scope) => gpu.release_scope(scope),
            None => Ok(()),
        }
    }

    pub fn load_scene(
        &mut self,
        gpu: &mut Gpu,
        desc: &SceneDesc,
        store: &Arc<AssetStore>,
    ) -> Result<SceneStats> {
        self.unload_scene(gpu)?;
        gpu.open_scope()?;
        let made = Scene::new(gpu, desc, store, self.studio.is_some());
        let scope = gpu.close_scope()?;
        let scene = match made {
            Ok(scene) => scene,
            Err(error) => {
                gpu.release_scope(scope)?;
                return Err(error);
            }
        };
        self.scene_scope = Some(scope);
        let stats = scene.stats;
        if desc
            .materials
            .iter()
            .any(|material| material.flags.contains(MaterialFlags::SEA))
        {
            self.targets.ensure_sea(gpu)?;
            if self.ripples.is_none() {
                self.ripples = Some(Ripples::new(gpu)?);
            }
        }
        self.scene = Some(scene);
        self.previous = None;
        let states = self.second.iter_mut().chain(&mut self.panes);
        states.for_each(SecondEye::forget);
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
            scene.lamps.follow(instance, transform.as_ref());
            match &scene.live {
                Some(live) if live.is_live(instance) => {
                    if let Some(slot) = live.slot(instance) {
                        scene.guides.place_spawned(slot, transform);
                    }
                }
                _ => scene.guides.place(instance, transform),
            }
        }
    }

    pub fn actor(&mut self, instance: usize) -> Option<Actor<'_>> {
        self.scene.as_mut()?.actors.actor(instance)
    }

    pub fn set_volumes(&mut self, emitters: &[VolumeEmitter]) {
        self.volumes.set(emitters);
    }

    pub fn set_studio(&mut self, studio: Studio) {
        if let Some(current) = &mut self.studio {
            *current = studio;
        }
    }

    pub fn output(&self) -> [u32; 2] {
        self.output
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

    pub fn describe_graph(&self) -> String {
        self.graph.describe()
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
        self.switch_generation(gpu)?;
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
        self.second.iter_mut().for_each(SecondEye::forget);
        self.leave_panes(gpu)?;
        let camera = Camera::on_monitor(view, self.output);
        self.render_cameras(gpu, &[camera], &Moment::of(view), environment)
    }

    fn render_cameras<'a>(
        &mut self,
        gpu: &'a mut Gpu,
        cameras: &[Camera],
        moment: &Moment,
        environment: &Environment,
    ) -> Result<Commands<'a>> {
        self.headset = cameras[0].order != 0;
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
            scene.lamps.prepare();
            scene.decals.prepare();
            scene.particles.prepare(gpu, moment.delta)?;
            if let Some(live) = &mut scene.live {
                live.upload(gpu)?;
            }
            scene.actors.upload(gpu)?;
            if let Some(tracks) = &mut scene.tracks {
                tracks.update(moment.time);
                tracks.upload(gpu)?;
                tracks.finish();
            }
        }
        if let Some(ripples) = &mut self.ripples {
            ripples.prepare(gpu, cameras[0].eye, cameras[0].forward, moment.time)?;
        }
        self.prepare_effects(gpu)?;
        self.prepare_lines(gpu)?;
        let mut frames = [FrameData::zeroed(); MAX_PANES];
        let mut addresses = [0; MAX_PANES];
        for (index, camera) in cameras.iter().enumerate() {
            (frames[index], addresses[index]) = self.for_eye(index, |renderer| {
                renderer.prepare_eye(gpu, camera, moment, environment)
            })?;
        }
        let frames = &frames[..cameras.len()];
        self.prepare_generation(gpu, &frames[0])?;
        self.restart = false;
        for pose in self.scene.iter().flat_map(|scene| &scene.poses) {
            gpu.write(
                pose.buffers[gpu.frame_slot()],
                0,
                bytemuck::cast_slice(&pose.vertices),
            )?;
        }
        self.declare(frames, &addresses);
        self.graph.prepare(gpu)?;
        let mut commands = gpu.begin_frame()?;
        commands.update_pool()?;
        if let Some(scene) = &mut self.scene {
            scene.lamps.upload(&mut commands)?;
            scene.decals.upload(&mut commands)?;
            scene.textures.record(&mut commands)?;
        }
        self.boards.upload(&mut commands)?;
        self.sheet.upload(&mut commands)?;
        self.graph.execute(&mut commands, |commands, name, work| {
            self.record(commands, name, work, &frames[0])
        })?;
        self.offer_picture(&mut commands);
        if let Some(scene) = &mut self.scene {
            scene.textures.collect(&mut commands)?;
        }
        self.lines.clear();
        self.sheet.clear();
        self.internal = frames[0].size;
        for (index, data) in frames.iter().enumerate() {
            self.for_eye(index, |renderer| {
                if let Some(reservoirs) = &mut renderer.reservoirs {
                    reservoirs.fresh = false;
                }
                renderer.previous = Some(*data);
            });
        }
        if self.composed {
            self.previous = Some(frames[0]);
        }
        self.index = self.index.wrapping_add(1);
        Ok(commands)
    }

    fn prepare_eye(
        &mut self,
        gpu: &mut Gpu,
        camera: &Camera,
        moment: &Moment,
        environment: &Environment,
    ) -> Result<(FrameData, u64)> {
        self.prepare_reservoirs(gpu)?;
        let mut data = self.frame_data(gpu, camera, moment, environment)?;
        if self.restart {
            data.reset = 1;
        }
        if let Some(backdrop) = &self.backdrop {
            backdrop.apply(&mut data);
        }
        self.apply_effects(gpu, &mut data)?;
        self.volumes.apply(gpu, &mut data)?;
        let eye = camera.pane as usize;
        self.boards.aim(eye, &data);
        if !self.boards.is_empty(eye) {
            data.boards = self.boards.write(gpu)?;
        }
        data.hidden = self.hidden.address(gpu, camera)?;
        let constants = self.constants[gpu.frame_slot()];
        gpu.write(constants, 0, bytes_of(&data))?;
        Ok((data, gpu.address(constants)?))
    }
}
