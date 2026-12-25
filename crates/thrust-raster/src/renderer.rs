use crate::actors::Actor;
use crate::backend::{Backend, Limits};
use crate::cascades::{Eye, Shadows};
use crate::frame::{CASCADES, Frame, FrameCopy, FrameData, FrameInput};
use crate::lamps::CELLS;
use crate::materials::Layer;
use crate::passes;
use crate::quality::Quality;
use crate::scene::{COPIES, Scene};
use crate::sky::SkyLight;
use crate::world::Moment;
use thrust_asset::{AssetStore, TextureCoding, Vertex};
use thrust_core::math::{Affine3A, Vec3};
use thrust_core::{Error, Result, ScaleController, ScaleLimits, bytemuck};
use thrust_scene::{
    Canvas, Environment, Instance, Material, SceneDesc, SceneMesh, SceneStats, Sky, Studio, View,
};

pub struct RendererConfig {
    pub output: [u32; 2],
    pub quality: Quality,
    pub coding: Option<TextureCoding>,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct FrameStats {
    pub gpu_milliseconds: Option<f32>,
    pub draws: u32,
    pub instances: u32,
    pub shadow_instances: u32,
    pub triangles: u64,
    pub lamps: u32,
    pub render_scale: f32,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct MemoryUse {
    pub textures: usize,
    pub geometry: usize,
    pub targets: usize,
}

pub struct Renderer<B: Backend> {
    device: B,
    quality: Quality,
    scale: Option<ScaleController>,
    shadows: Shadows,
    sky: SkyLight<B>,
    copies: Vec<FrameCopy<B>>,
    scene: Option<Scene<B>>,
    index: usize,
    stats: FrameStats,
    studio: Studio,
}

const SMALLEST_SCALE: f32 = 0.5;
const SCALE_STEP: f32 = 0.1;

fn no_scene() -> Error {
    Error::new("raster.scene", "load a scene first")
}

fn copies<B: Backend>(device: &B, quality: &Quality) -> Result<Vec<FrameCopy<B>>> {
    let copies = (0..COPIES).map(|_| FrameCopy::new(device, quality.lamp_layers()));
    copies.collect()
}

fn controller(limits: &Limits, quality: &Quality) -> Option<ScaleController> {
    let highest = quality.render_scale;
    (quality.frame_budget > 0.0 && limits.exact_timer).then(|| {
        ScaleController::new(ScaleLimits {
            lowest: highest * SMALLEST_SCALE,
            highest,
            first: highest,
            step: highest * SCALE_STEP,
            budget: quality.frame_budget,
        })
    })
}

impl<B: Backend> Renderer<B> {
    pub fn new(context: B::Context, config: &RendererConfig) -> Result<Self> {
        let device = B::new(context, config)?;
        let limits = device.limits();
        let quality = config.quality.checked(limits.samples, limits.largest_texture);
        if quality.studio && !limits.studio {
            return Err(Error::new("raster.studio", "this renderer has no studio"));
        }
        Ok(Self {
            sky: SkyLight::new(&device)?,
            copies: copies(&device, &quality)?,
            scene: None,
            index: 0,
            stats: FrameStats::default(),
            studio: Studio::default(),
            scale: controller(&limits, &quality),
            shadows: Shadows::new(),
            quality,
            device,
        })
    }

    pub fn load_scene(&mut self, desc: &SceneDesc, store: &AssetStore) -> Result<SceneStats> {
        self.device.make_current()?;
        if let Some(scene) = self.scene.take() {
            scene.delete(&self.device);
        }
        let scene = Scene::new(&self.device, desc, store, &self.quality)?;
        self.device.check("load scene")?;
        self.shadows.forget();
        Ok(self.scene.insert(scene).stats)
    }

    pub fn change_quality(&mut self, quality: Quality) -> Result<()> {
        self.device.make_current()?;
        let limits = self.device.limits();
        let quality = quality.checked(limits.samples, limits.largest_texture);
        let copies = copies(&self.device, &quality)?;
        if let Err(error) = self.device.change_quality(&quality) {
            for copy in copies {
                copy.delete(&self.device);
            }
            return Err(error);
        }
        if let Some(scene) = self.scene.take() {
            scene.delete(&self.device);
        }
        for copy in std::mem::replace(&mut self.copies, copies) {
            copy.delete(&self.device);
        }
        self.quality = quality;
        self.scale = controller(&limits, &quality);
        self.shadows.forget();
        Ok(())
    }

    pub fn resize(&mut self, output: [u32; 2]) -> Result<()> {
        if output == self.device.output() || output.contains(&0) {
            return Ok(());
        }
        self.device.make_current()?;
        self.device.resize(output, &self.scaled())
    }

    fn scaled(&self) -> Quality {
        Quality {
            render_scale: self
                .scale
                .as_ref()
                .map_or(self.quality.render_scale, ScaleController::scale),
            ..self.quality
        }
    }

    fn follow_budget(&mut self) -> Result<()> {
        let time = self.device.gpu_milliseconds();
        if let (Some(control), Some(time)) = (&mut self.scale, time)
            && control.record(time)
        {
            self.device.resize(self.device.output(), &self.scaled())?;
        }
        self.stats.gpu_milliseconds = time.or(self.stats.gpu_milliseconds);
        Ok(())
    }

    pub fn set_studio(&mut self, studio: Studio) {
        self.studio = studio;
    }

    pub fn show_overlay(&mut self, canvas: Option<&Canvas>) -> Result<()> {
        self.device.make_current()?;
        self.device
            .show_overlay(canvas.map(|canvas| (canvas.size, bytemuck::cast_slice(canvas.pixels()))))
    }

    pub fn guide(&mut self, instance: usize, transform: Option<Affine3A>) {
        if let Some(scene) = &mut self.scene {
            scene.guide(instance, transform);
        }
    }

    pub fn actor(&mut self, instance: usize) -> Option<Actor<'_>> {
        self.scene.as_mut()?.actor(instance)
    }

    pub fn pose(&mut self, mesh: usize, part: usize) -> Option<&mut [Vertex]> {
        self.scene.as_mut()?.pose(mesh, part)
    }

    pub fn add_material(&mut self, material: &Material) -> Result<usize> {
        self.device.make_current()?;
        let scene = self.scene.as_mut().ok_or_else(no_scene)?;
        scene.add_material(&self.device, material)
    }

    pub fn remove_material(&mut self, material: usize) -> Result<()> {
        self.scene
            .as_mut()
            .ok_or_else(no_scene)?
            .remove_material(material)
    }

    pub fn add_mesh(&mut self, mesh: &SceneMesh) -> Result<usize> {
        self.device.make_current()?;
        let scene = self.scene.as_mut().ok_or_else(no_scene)?;
        scene.add_mesh(&self.device, mesh)
    }

    pub fn remove_mesh(&mut self, mesh: usize) -> Result<()> {
        self.scene.as_mut().ok_or_else(no_scene)?.remove_mesh(mesh)
    }

    pub fn add_instance(&mut self, instance: &Instance) -> Result<usize> {
        self.scene.as_mut().ok_or_else(no_scene)?.add_instance(instance)
    }

    pub fn remove_instance(&mut self, instance: usize) -> Result<()> {
        self.scene
            .as_mut()
            .ok_or_else(no_scene)?
            .remove_instance(instance)
    }

    pub fn quality(&self) -> Quality {
        self.quality
    }

    pub fn stats(&self) -> FrameStats {
        self.stats
    }

    pub fn memory(&self) -> MemoryUse {
        let scene = self.scene.as_ref();
        let copies = self.copies.iter().map(FrameCopy::bytes).sum::<usize>();
        MemoryUse {
            textures: scene.map_or(0, |scene| scene.materials.texture_bytes) + self.sky.bytes(),
            geometry: scene.map_or(0, Scene::buffer_bytes) + copies,
            targets: self.device.target_bytes(),
        }
    }

    pub fn texture_side(&self) -> u32 {
        self.scene
            .as_ref()
            .map_or(0, |scene| scene.materials.texture_side)
    }

    pub fn device_name(&self) -> Result<String> {
        self.device.make_current()?;
        Ok(self.device.describe())
    }

    pub fn problems(&self) -> Result<u32> {
        self.device.make_current()?;
        Ok(self.device.problems())
    }

    pub fn wait_idle(&self) -> Result<()> {
        self.device.make_current()?;
        self.device.wait_idle()
    }

    pub fn present(&mut self) -> Result<()> {
        self.device.make_current()?;
        self.device.present()
    }

    pub fn read_picture(&self) -> Result<Vec<u8>> {
        self.device.make_current()?;
        self.device.read_picture()
    }

    pub fn render(&mut self, view: &View, environment: &Environment) -> Result<()> {
        self.device.make_current()?;
        if self.scene.is_none() {
            return Err(no_scene());
        }
        self.device.begin_frame()?;
        self.follow_budget()?;
        let scene = self.scene.as_mut().ok_or_else(no_scene)?;
        let device = &self.device;
        let studio = &self.studio;
        let (sky, exposure) = if self.quality.studio {
            let sky = Sky {
                light: studio.light_direction,
                light_color: studio.light_color,
                light_angle: studio.light_angle,
                night: studio.lamps,
                ..environment.sky()
            };
            (sky, studio.exposure)
        } else {
            let sky = environment.sky();
            let light = &mut self.sky;
            let exposure = light.update(device, environment, &sky, view.reset, view.delta)?;
            (sky, exposure)
        };
        let [width, height] = device.output().map(|side| side as f32);
        let tan = (view.vertical_fov * 0.5).tan();
        let forward = view.forward.normalize();
        let right = forward.cross(Vec3::Y).normalize_or(Vec3::X);
        let eye = Eye {
            place: view.eye,
            right,
            up: right.cross(forward),
            forward,
            tan: [tan * width / height, tan],
        };
        if view.reset || sky.light_color.max_element() <= 0.0 {
            self.shadows.forget();
        }
        let mut fresh = [false; CASCADES];
        if sky.light_color.max_element() > 0.0 {
            fresh = self.shadows.update(&eye, sky.light, &self.quality);
        }
        let mut volumes = [eye.volume(); CASCADES + 1];
        let mut shadows = [None; CASCADES];
        let mut views = 1;
        for (layer, cascade) in self.shadows.cascades().iter().enumerate() {
            if let Some(cascade) = cascade.filter(|_| fresh[layer]) {
                volumes[views] = cascade.volume;
                shadows[layer] = Some(views);
                views += 1;
            }
        }
        let moment = Moment {
            eye: view.eye,
            time: view.time,
            pixels: device.inner()[1] as f32 / (tan * self.quality.smallest_pixels),
            environment,
        };
        let world = &mut scene.world;
        world.animate(&scene.meshes.shapes, &moment);
        scene.actors.flush(device, |instance, center, radius| {
            world.reshape(instance, center, radius);
        })?;
        world.flush(device)?;
        scene.meshes.flush(device)?;
        world.cull(&volumes[..views], &moment);

        self.index = (self.index + 1) % COPIES;
        let copy = &self.copies[self.index];
        let data = FrameData::new(&FrameInput {
            view,
            environment,
            sky: &sky,
            light: &self.sky,
            eye: &eye,
            cascades: self.shadows.cascades(),
            exposure,
            size: device.inner(),
            shadow_side: self.quality.shadow_side,
            studio,
        });
        device.write_buffer(&copy.frame, 0, bytemuck::bytes_of(&data))?;
        self.stats = FrameStats {
            gpu_milliseconds: self.stats.gpu_milliseconds,
            render_scale: device.inner()[1] as f32 / device.output()[1] as f32,
            ..FrameStats::default()
        };
        if sky.night > 0.0 {
            scene.lamps.assign(&eye, &volumes[0]);
            self.stats.lamps = scene.lamps.shown as u32;
            device.write_buffer(&copy.lamps, 0, bytemuck::bytes_of(&scene.lamps.data))?;
            let width = CELLS[0] * CELLS[2];
            let height = CELLS[1] * self.quality.lamp_layers() as usize;
            device.write_texture(&copy.cells, 0, [0, 0, width, height], &scene.lamps.cells)?;
        }
        let list = bytemuck::cast_slice(&scene.world.visible);
        device.write_buffer(&scene.visible[self.index], 0, list)?;

        let frame = Frame {
            scene,
            copy,
            sky: self.sky.texture(),
            index: self.index,
            shadows,
            views,
        };
        self.stats.count(&frame);
        passes::draw(&mut self.device, &frame, self.quality.early_depth)
    }
}

impl FrameStats {
    fn count<B: Backend>(&mut self, frame: &Frame<B>) {
        for view in 0..frame.views {
            for batch in [Layer::Solid, Layer::Water, Layer::Veil]
                .into_iter()
                .filter(|layer| view == 0 || *layer == Layer::Solid)
                .flat_map(|layer| frame.batches(view, layer))
            {
                self.draws += 1;
                self.triangles += u64::from(batch.part.indices / 3) * u64::from(batch.count);
            }
            let seen = frame.scene.world.seen(view);
            if view == 0 {
                self.instances = seen;
            } else {
                self.shadow_instances += seen;
            }
        }
    }
}
