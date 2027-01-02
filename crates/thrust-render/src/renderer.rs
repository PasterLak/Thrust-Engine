mod bake;
mod between;
mod direct;
mod drawn;
mod dressing;
mod effects;
mod enlarging;
mod eyes;
mod framing;
mod hosting;
mod inhabitants;
mod landing;
mod moving;
mod output;
mod pace;
mod panes;
mod panini;
mod passes;
mod pipelines;
mod population;
mod projection;
mod raster;
mod record;
mod reservoirs;
mod room_light;
mod rooms;
mod screen_effects;
mod shaders;
mod smoking;
mod still;
mod sun;
mod surface;
mod upscaling;
mod vendor;

use crate::backdrops::Shown;
use crate::boards::Boards;
use crate::frame::FrameData;
use crate::globes::Globes;
use crate::hidden::Hidden;
use crate::interior::Rooms;
use crate::lines::Lines;
use crate::loading::Scene;
use crate::place::Place;
use crate::quads::Quads;
use crate::resolution::ResolutionScaler;
use crate::ripples::Ripples;
use crate::roofs::Roofs;
use crate::ruts::Ruts;
use crate::scene::{MaterialFlags, View};
use crate::settings::Settings;
use crate::sheet::Sheet;
use crate::shroud::Shroud;
use crate::sprites::Sprites;
use crate::sun::Environment;
use crate::sun_pages::SunPages;
use crate::targets::Targets;
use crate::volumes::{VolumeEmitter, Volumes};
use crate::{OwnAir, Studio};
use effects::{PATH_PASS, PathTracer};
use eyes::{Moment, SecondEye, first_exposure, unusable};
use pace::{SeaPace, SkyPace};
use pipelines::{Pipelines, keep_pipelines};
use record::Work;
use reservoirs::Reservoirs;
use screen_effects::ScreenEffects;
use shaders::{LiveShaders, PIPELINE_FILE};
use std::sync::Arc;
use std::time::Instant;
use thrust_asset::AssetStore;
use thrust_core::bytemuck::{Zeroable, bytes_of};
use thrust_core::math::Vec3;
use thrust_core::world::Origin;
use thrust_core::{Error, Result};
use thrust_gpu::{BufferId, BufferKind, Commands, Gpu, PassTiming, Scope, UpscalerVendor};
use thrust_graph::Graph;

const LIGHT_LIMIT: usize = 64;
use crate::turns::COPIES as FRAME_COPIES;

pub(crate) use eyes::Camera;
pub use hosting::Traced;
pub use panes::{Lens, MAX_PANES, Pane, Panes};
pub(crate) use panini::bent;
#[cfg(test)]
pub(crate) use projection::projection;
pub use still::{Still, StillDesc, StillProgress};
pub use thrust_scene::Eyes;
pub use upscaling::UpscalerSupport;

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
    origin: Origin,
    home: Vec3,
    waiting_shift: Option<Vec3>,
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
    overlay_corner: [u32; 2],
    restart: bool,
    roll: f32,
    flash: f32,
    sky_pace: SkyPace,
    sea_pace: SeaPace,
    reservoirs: Option<Reservoirs>,
    paths: PathTracer,
    focus: f32,
    studio: Option<Studio>,
    rooms: Option<Rooms>,
    shroud: Option<Shroud>,
    globes: Option<Globes>,
    sprites: Option<Sprites>,
    ruts: Option<Ruts>,
    quads: Option<Quads>,
    roofs: Option<Roofs>,
    sun: Option<SunPages>,
    second: Option<SecondEye>,
    panes: Vec<SecondEye>,
    composed: bool,
    watchers: [[f32; 4]; MAX_PANES - 1],
    corners: [Option<[u32; 2]>; MAX_PANES],
    headset: bool,
    boards: Boards,
    backdrop: Option<Shown>,
    own_air: Option<OwnAir>,
    lines: Lines,
    sheet: Sheet,
    sheet_records: Option<u64>,
    line_records: Option<u64>,
    hidden: Hidden,
    ripples: Option<Ripples>,
    between: Option<between::Generation>,
    effects: ScreenEffects,
}

fn possible(gpu: &Gpu, settings: Settings) -> Settings {
    if gpu.caps().rays {
        settings
    } else {
        settings.without_rays()
    }
}

impl Renderer {
    pub fn new(gpu: &mut Gpu, config: &RendererConfig, store: &AssetStore) -> Result<Self> {
        Self::build(gpu, config, store, Place::World)
    }

    pub fn for_studio(
        gpu: &mut Gpu,
        config: &RendererConfig,
        store: &AssetStore,
        studio: Studio,
    ) -> Result<Self> {
        let mut renderer = Self::build(gpu, config, store, Place::Studio)?;
        renderer.studio = Some(studio);
        Ok(renderer)
    }

    fn build(gpu: &mut Gpu, config: &RendererConfig, store: &AssetStore, place: Place) -> Result<Self> {
        if !gpu.has_pipeline_cache() {
            gpu.load_pipeline_cache(&store.side_file(PIPELINE_FILE))?;
        }
        let pipelines = Pipelines::new(gpu, store, place)?;
        keep_pipelines(gpu);
        Self::assemble(gpu, config, pipelines)
    }

    pub fn prepare(
        gpu: &mut Gpu,
        config: &RendererConfig,
        store: &Arc<AssetStore>,
        features: MaterialFlags,
    ) -> Result<Self> {
        Self::with_surfaces(gpu, config, store, features, &[])
    }

    fn assemble(gpu: &mut Gpu, config: &RendererConfig, pipelines: Pipelines) -> Result<Self> {
        let mut graph = Graph::default();
        let size = size_of::<FrameData>() as u64;
        let settings = Settings {
            scale: config.fixed_scale,
            ..Settings::default()
        };
        let settings = possible(gpu, settings);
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
            exposure: first_exposure(gpu)?,
            scene: None,
            scene_scope: None,
            scaler: ResolutionScaler::new(config.target_milliseconds, config.fixed_scale),
            output: config.output,
            previous: None,
            origin: Origin::default(),
            home: Vec3::ZERO,
            waiting_shift: None,
            index: 0,
            timings: Vec::with_capacity(32),
            gpu_milliseconds: 0.0,
            wait_milliseconds: 0.0,
            internal: [0; 2],
            settings,
            dlss_size: None,
            neural_size: None,
            overlay: None,
            overlay_visible: false,
            overlay_corner: [0; 2],
            restart: false,
            roll: 0.0,
            flash: 0.0,
            sky_pace: SkyPace::default(),
            sea_pace: SeaPace::default(),
            reservoirs: None,
            paths: PathTracer::default(),
            focus: 0.0,
            studio: None,
            rooms: None,
            shroud: None,
            globes: None,
            sprites: None,
            ruts: None,
            quads: None,
            roofs: None,
            sun: None,
            second: None,
            panes: Vec::new(),
            composed: false,
            watchers: [[0.0; 4]; MAX_PANES - 1],
            corners: [None; MAX_PANES],
            headset: false,
            boards: Boards::new(gpu)?,
            backdrop: None,
            own_air: None,
            lines: Lines::default(),
            sheet: Sheet::default(),
            sheet_records: None,
            line_records: None,
            hidden: Hidden::default(),
            ripples: None,
            between: None,
            effects: ScreenEffects::default(),
        })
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

    pub fn apply(&mut self, gpu: &mut Gpu, wanted: Settings) -> Result<()> {
        let settings = possible(gpu, wanted);
        if settings != self.settings {
            self.graph.forget();
        }
        let light = |settings: &Settings| (settings.lighting, settings.global_illumination > 0);
        self.restart |= light(&settings) != light(&self.settings);
        let wide = settings.paper_white.is_some() != self.settings.paper_white.is_some();
        let before = self.settings.paper_white;
        if let Err(error) = self.apply_upscaling(gpu, settings) {
            self.settings.paper_white = before;
            return Err(error);
        }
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

    fn internal_size(&self) -> [u32; 2] {
        let own = self.scaler.size(self.output);
        match self.dlss_size {
            Some(least) if self.headset => std::array::from_fn(|side| own[side].max(least[side])),
            Some(size) => size,
            None => own,
        }
    }

    fn uses_dlss(&self) -> bool {
        self.dlss_size.is_some() && self.settings.upscaler.vendor() == Some(UpscalerVendor::Dlss)
    }

    fn reconstructing(&self) -> bool {
        self.settings.ray_reconstruction && self.uses_dlss()
    }

    pub fn render<'a>(
        &mut self,
        gpu: &'a mut Gpu,
        view: &View,
        environment: &Environment,
    ) -> Result<Commands<'a>> {
        self.second.iter_mut().for_each(SecondEye::forget);
        self.leave_panes(gpu)?;
        let camera = self.monitor(view)?;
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
        self.paths.wanted &= gpu.caps().rays;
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
        }
        self.follow_ground(gpu, cameras[0].eye, false)?;
        if let Some(scene) = &mut self.scene {
            scene.guides.upload(gpu)?;
            scene.placement.upload(gpu)?;
            scene.particles.prepare(gpu, moment.delta)?;
            scene.particles.extras.light(&mut scene.lamps);
            scene.lamps.prepare();
            scene.decals.prepare();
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
        if let Some(shroud) = &mut self.shroud {
            shroud.upload(gpu)?;
        }
        if let Some(globes) = &mut self.globes {
            globes.upload(gpu, self.origin.place(cameras[0].eye))?;
        }
        self.upload_ground(gpu)?;
        if let Some(quads) = &mut self.quads {
            quads.upload(gpu)?;
        }
        if let Some(sprites) = &mut self.sprites {
            sprites.upload(gpu)?;
        }
        if let Some(ruts) = &mut self.ruts {
            ruts.upload(gpu)?;
        }
        if let Some(ripples) = &mut self.ripples {
            ripples.prepare(gpu, cameras[0].eye, cameras[0].forward, moment.time)?;
        }
        self.prepare_effects(gpu)?;
        self.pace_sky(moment);
        self.pace_sea(moment);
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
        if let Some(scene) = &mut self.scene {
            scene.stir(gpu)?;
        }
        self.declare(frames, &addresses);
        self.declare_quads(gpu, false)?;
        self.graph.prepare(gpu)?;
        let shift = self.take_shift(gpu)?;
        let mut commands = gpu.begin_frame()?;
        self.record_shift(&mut commands, shift)?;
        commands.update_pool()?;
        if let Some(scene) = &mut self.scene {
            scene.lamps.upload(&mut commands)?;
            scene.decals.upload(&mut commands)?;
            scene.textures.record(&mut commands)?;
            scene.placement.record(&mut commands, scene.instances)?;
        }
        self.boards.upload(&mut commands)?;
        self.sheet.upload(&mut commands)?;
        self.graph.execute(&mut commands, |commands, name, work| {
            self.record(commands, name, work, &frames[0])
        })?;
        self.offer_picture(&mut commands);
        if let Some(scene) = &mut self.scene {
            scene.textures.collect(&mut commands)?;
            scene.settle();
        }
        self.lines.clear();
        self.sheet.clear();
        self.rooms.iter_mut().for_each(Rooms::remember);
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
        if let Some(air) = self.own_air.as_ref().filter(|_| !self.confined()) {
            crate::studio::breathe(air, &mut data);
        }
        self.apply_effects(gpu, &mut data)?;
        self.volumes.apply(gpu, &mut data)?;
        self.apply_direct(gpu, &mut data)?;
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
