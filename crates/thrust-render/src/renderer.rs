mod bake;
mod passes;
mod projection;
mod reservoirs;

use crate::canvas::Canvas;
use crate::frame::FrameData;
use crate::loading::Scene;
use crate::resolution::ResolutionScaler;
use crate::scene::{SceneDesc, SceneStats};
use crate::settings::{Settings, Upscaler};
use crate::studio::{Studio, StudioData};
use crate::sun::Environment;
use crate::targets::Targets;
use projection::{halton, projection};
use reservoirs::Reservoirs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use thrust_asset::{AssetStore, Vertex};
use thrust_core::bytemuck::{self, Zeroable, bytes_of};
use thrust_core::math::{Affine3A, Vec2, Vec3};
use thrust_core::{Error, Result};
use thrust_gpu::{BufferId, BufferKind, Commands, Gpu, ImageId, PassTiming, PipelineId};
use thrust_shader::Compiler;

const PASSES: [&str; 19] = [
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

    pub fn set_studio(&mut self, studio: Studio) {
        if let Some(current) = &mut self.studio {
            *current = studio;
        }
    }

    pub fn textures_settled(&self) -> bool {
        self.scene.as_ref().is_some_and(|scene| scene.textures.settled())
    }

    pub fn screen(&self) -> ImageId {
        self.targets.screen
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

    #[cfg(feature = "dlss")]
    fn start_neural(&mut self, gpu: &mut Gpu, scale: f32) -> Result<()> {
        let sdk = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../third_party/sdk/dlss");
        let beside = std::env::current_exe()
            .ok()
            .and_then(|path| Some(path.parent()?.join("neural")))
            .filter(|folder| folder.is_dir());
        gpu.start_dlss(&sdk.join("bin"))?;
        let size = self
            .output
            .map(|extent| (extent as f32 * scale / 8.0).round() as u32 * 8);
        let size = [size[0].min(self.output[0]), size[1].min(self.output[1])];
        self.targets.ensure_neural(gpu, self.output)?;
        gpu.configure_neural(&beside.unwrap_or_else(|| sdk.join("neural")), size)?;
        self.neural_size = Some(size);
        Ok(())
    }

    #[cfg(not(feature = "dlss"))]
    fn start_neural(&mut self, _: &mut Gpu, _: f32) -> Result<()> {
        Err(Error::new("render.neural", "built without DLSS"))
    }

    #[cfg(feature = "dlss")]
    fn start_upscaler(&mut self, gpu: &mut Gpu) -> Result<()> {
        use thrust_gpu::DlssMode;
        let mode = match self.settings.upscaler {
            Upscaler::BuiltIn => return Ok(()),
            Upscaler::DlssNative => DlssMode::Native,
            Upscaler::DlssQuality => DlssMode::Quality,
            Upscaler::DlssBalanced => DlssMode::Balanced,
            Upscaler::DlssPerformance => DlssMode::Performance,
        };
        gpu.start_dlss(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../third_party/sdk/dlss/bin"))?;
        self.targets.ensure_upscaler_depth(gpu, self.output)?;
        let mut outcome = Ok(());
        if self.settings.ray_reconstruction {
            self.targets.ensure_guides(gpu, self.output)?;
            match gpu.configure_dlss(mode, self.output, true) {
                Ok(size) => self.dlss_size = Some(size),
                Err(error) => {
                    self.settings.ray_reconstruction = false;
                    outcome = Err(error);
                }
            }
        }
        if self.dlss_size.is_none() {
            self.dlss_size = Some(gpu.configure_dlss(mode, self.output, false)?);
        }
        outcome
    }

    #[cfg(not(feature = "dlss"))]
    fn start_upscaler(&mut self, _: &mut Gpu) -> Result<()> {
        match self.settings.upscaler {
            Upscaler::BuiltIn => Ok(()),
            _ => Err(Error::new("render.dlss", "built without DLSS")),
        }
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
        self.gpu_milliseconds = self.timings.iter().map(|pass| pass.milliseconds).sum();
        self.scaler.update(self.gpu_milliseconds);
        if let Some(scene) = &mut self.scene {
            scene.textures.set_budget(gpu, self.settings.texture_budget);
            scene.textures.prepare(gpu)?;
            scene.guides.upload(gpu)?;
        }
        self.prepare_reservoirs(gpu)?;
        let mut data = self.frame_data(gpu, view, environment)?;
        if self.restart {
            data.reset = 1;
            self.restart = false;
        }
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

    fn frame_data(&self, gpu: &Gpu, view: &View, environment: &Environment) -> Result<FrameData> {
        let scene = self
            .scene
            .as_ref()
            .ok_or_else(|| Error::new("render.no_scene", "load a scene first"))?;
        let sky = environment.sky();
        let (now, before) = ((self.index & 1) as usize, (self.index & 1 ^ 1) as usize);
        let size = self.internal_size();
        let reservoirs = match &self.reservoirs {
            Some(reservoirs) => reservoirs.addresses(gpu, now)?,
            None => [0; 2],
        };
        let neural = targets_neural(&self.targets);
        let guides = self
            .targets
            .guides
            .map_or([0; 4], |images| images.map(ImageId::slot));
        let overlay = self.overlay.filter(|_| self.overlay_visible);
        let aspect = self.output[0] as f32 / self.output[1] as f32;
        let tan_y = (view.vertical_fov * 0.5).tan();
        let right = view.forward.cross(Vec3::Y).normalize();
        let up = right.cross(view.forward);
        let view_projection = projection(view.eye, right / (tan_y * aspect), up / tan_y, view.forward);
        let ratio = self.output[0] as f32 / size[0] as f32;
        let reconstructing = self.reconstructing();
        let phases = ((8.0 * ratio * ratio).ceil() as u32).max(if reconstructing { 64 } else { 1 });
        let phase = self.index % phases + 1;
        let targets = &self.targets;
        let mut data = FrameData {
            view_projection,
            previous_view_projection: view_projection,
            eye: view.eye,
            time: view.time,
            right,
            tan_x: tan_y * aspect,
            up,
            tan_y,
            forward: view.forward,
            index: self.index,
            previous_eye: view.eye,
            delta: view.delta,
            jitter: Vec2::new(halton(phase, 2) - 0.5, halton(phase, 3) - 0.5),
            size,
            previous_size: size,
            output_size: self.output,
            light_direction: sky.light,
            light_angle: sky.light_angle,
            light_color: sky.light_color,
            night: sky.night,
            sun_direction: sky.sun,
            cloud_cover: environment.cloud_cover + (0.97 - environment.cloud_cover) * environment.rain,
            moon_direction: sky.moon,
            light_count: scene.light_count,
            geometries: gpu.address(scene.geometries)?,
            materials: gpu.address(scene.textures.materials)?,
            lights: gpu.address(scene.lights)?,
            exposure: gpu.address(self.exposure)?,
            instances: gpu.address(scene.instances)?,
            animated: gpu.address(scene.animated)?,
            previous_transforms: gpu.address(scene.previous)?,
            deforms: gpu.address(scene.deforms)?,
            overlay: match overlay {
                Some((buffers, _)) => gpu.address(buffers[gpu.frame_slot()])?,
                None => 0,
            },
            feedback: gpu.address(scene.textures.feedback)?,
            rooms: gpu.address(scene.rooms)?,
            room_light: gpu.address(scene.room_light)?,
            bake: 0,
            depth: targets.depth[now].slot(),
            previous_depth: targets.depth[before].slot(),
            normals: targets.normals[now].slot(),
            previous_normals: targets.normals[before].slot(),
            albedo: targets.albedo.slot(),
            material: targets.material.slot(),
            motion: targets.motion.slot(),
            light: targets.light.slot(),
            light_history: targets.light_history[before].slot(),
            next_light_history: targets.light_history[now].slot(),
            moments: targets.moments[now].slot(),
            previous_moments: targets.moments[before].slot(),
            filter_a: targets.filter_a.slot(),
            filter_b: targets.filter_b.slot(),
            hdr: targets.hdr.slot(),
            resolved: targets.resolved[now].slot(),
            previous_resolved: targets.resolved[before].slot(),
            sky: targets.sky.slot(),
            screen: targets.screen.slot(),
            reset: 1,
            debug: view.debug,
            resolved_mips: targets.resolved_mips,
            rain: environment.rain,
            wetness: environment.wetness,
            instance_count: scene.instance_count,
            shelter: targets.shelter.slot(),
            fog: targets.fog[now].slot(),
            previous_fog: targets.fog[before].slot(),
            fog_sum: targets.fog_sum.slot(),
            wind: environment.wind,
            previous_time: view.time,
            mist: environment.mist * self.settings.fog + (self.settings.fog - 1.0).max(0.0) * 0.5,
            features: self.settings.features()
                | u32::from(reconstructing) << 8
                | u32::from(reservoirs[0] != 0) << 9,
            brightness: self.settings.brightness,
            overlay_size: overlay.map_or([0; 2], |(_, size)| size),
            neural_size: self.neural_size.unwrap_or([0; 2]),
            neural_color: neural[0],
            neural_motion: neural[1],
            neural_output: neural[2],
            picture_filter: self.settings.filter as u32,
            filter_strength: self.settings.filter_strength,
            cloud_noise: targets.cloud_noise.slot(),
            anisotropy: self.settings.sampler(),
            sharpness: self.settings.sharpness,
            wind_heading: environment.wind_heading,
            guide_diffuse: guides[0],
            guide_specular: guides[1],
            guide_normals: guides[2],
            guide_distance: guides[3],
            reservoirs: reservoirs[0],
            previous_reservoirs: reservoirs[1],
            guides: scene.guides.address(gpu)?,
            studio: StudioData::zeroed(),
        };
        if let Some(studio) = &self.studio {
            studio.apply(&mut data);
        }
        if let Some(previous) = &self.previous
            && !view.reset
        {
            data.previous_view_projection = previous.view_projection;
            data.previous_eye = previous.eye;
            data.previous_time = previous.time;
            data.previous_size = previous.size;
            data.reset = 0;
        }
        Ok(data)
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

fn targets_neural(targets: &Targets) -> [u32; 3] {
    targets.neural.map_or([0; 3], |images| images.map(ImageId::slot))
}
