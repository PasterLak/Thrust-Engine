mod drawing;

use crate::actors::Actor;
use crate::backend::{Backend, Limits};
use crate::boards::Boards;
use crate::cascades::Shadows;
use crate::crowd::Crowd;
use crate::frame::FrameCopy;
use crate::globes::Globes;
use crate::lamp_shadows::LampShadows;
use crate::materials::Layer;
use crate::probe::Probe;
use crate::quality::Quality;
use crate::scene::{COPIES, Scene};
use crate::sky::SkyLight;
use crate::soil::Soil;
use thrust_asset::{AssetStore, TextureCoding, Vertex};
use thrust_core::math::{Affine3A, Vec3};
use thrust_core::world::{Origin, Shift};
use thrust_core::{Error, HostLayer, Result, ScaleController, ScaleLimits, bytemuck};
use thrust_scene::{
    Board, Burst, Canvas, Decal, Ground, Instance, Lamp, MOST_SURFACE_SHADERS, Material, ParticleKind,
    SceneDesc, SceneMesh, SceneStats, Sky, Space, Studio, SurfaceShader,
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
    lamp_shadows: LampShadows,
    probe: Probe,
    sky: SkyLight<B>,
    copies: Vec<FrameCopy<B>>,
    scene: Option<Scene<B>>,
    index: usize,
    stats: FrameStats,
    studio: Studio,
    boards: Boards<B>,
    origin: Origin,
    globes: Globes<B>,
    soil: Option<Soil<B>>,
    surface_shaders: u8,
    roll: f32,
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
            boards: Boards::new(),
            origin: Origin::default(),
            globes: Globes::new(&device)?,
            soil: None,
            surface_shaders: 0,
            roll: 0.0,
            scale: controller(&limits, &quality),
            shadows: Shadows::new(),
            lamp_shadows: LampShadows::new(0),
            probe: Probe::default(),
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
        let limits = self.device.limits();
        self.origin = Origin::default();
        self.shadows.forget();
        self.lamp_shadows = LampShadows::new(if limits.effects {
            self.quality.lamp_shadows
        } else {
            0
        });
        self.probe.forget();
        Ok(self.scene.insert(scene).stats)
    }

    pub fn coding(&self) -> TextureCoding {
        self.device.limits().coding
    }

    pub fn refresh_texture(&mut self, store: &AssetStore, index: usize) -> Result<bool> {
        self.device.make_current()?;
        let scene = self.scene.as_mut().ok_or_else(no_scene)?;
        scene.materials.refresh(&self.device, store, &self.quality, index)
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

    pub fn origin(&self) -> Origin {
        self.origin
    }

    pub fn set_origin(&mut self, origin: Origin) {
        self.origin = origin;
    }

    pub fn shift(&mut self, shift: Shift) {
        let way = shift.meters();
        self.origin = self.origin.moved(shift);
        if let Some(scene) = &mut self.scene {
            scene.shift(way);
        }
        self.shadows.shift(way);
        self.lamp_shadows.shift(way);
        self.probe.shift(way);
        self.boards.shift(way);
        if let Some(soil) = &mut self.soil {
            soil.shift(way);
        }
    }

    pub fn set_space(&mut self, space: Option<&Space>) -> Result<()> {
        self.globes.set(space)
    }

    pub fn set_ground(&mut self, ground: Option<&Ground>) -> Result<()> {
        self.device.make_current()?;
        if let Some(soil) = self.soil.take() {
            soil.delete(&self.device);
        }
        let Some(ground) = ground else {
            return Ok(());
        };
        let space = self.globes.space();
        let globe = space.and_then(|space| space.globes.get(ground.globe));
        let missing = || Error::new("raster.ground", "a ground needs the globe it lies on");
        self.soil = Some(Soil::new(&self.device, ground, globe.ok_or_else(missing)?)?);
        self.device.check("set ground")
    }

    pub fn finish_ground(&mut self, eye: Vec3) -> Result<()> {
        self.device.make_current()?;
        self.follow_ground(eye, true)
    }

    pub fn is_ground_behind(&self) -> bool {
        self.soil.as_ref().is_some_and(Soil::is_behind)
    }

    fn follow_ground(&mut self, eye: Vec3, whole: bool) -> Result<()> {
        let (Some(soil), Some(space)) = (&mut self.soil, self.globes.space()) else {
            return Ok(());
        };
        let Some(globe) = space.globes.get(soil.globe()) else {
            return Ok(());
        };
        soil.follow(&self.device, globe, self.origin.place(eye), eye, whole)
    }

    fn follow_sun(&mut self, eye: Vec3, sky: &Sky) {
        let (Some(soil), Some(space)) = (&mut self.soil, self.globes.space()) else {
            return;
        };
        if let Some(globe) = space.globes.get(soil.globe()) {
            let light = (sky.light_color.max_element() > 0.0).then_some(sky.light);
            soil.follow_sun(light, self.origin, eye, globe);
        }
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

    pub fn guise(&mut self, guise: usize, _fresh: bool) -> Option<Actor<'_>> {
        self.scene.as_mut()?.actors.guise(guise)
    }

    pub fn crowd(&mut self) -> Option<Crowd<'_, B>> {
        self.scene.as_mut().map(Crowd::new)
    }

    pub fn pose(&mut self, mesh: usize, part: usize) -> Option<&mut [Vertex]> {
        self.scene.as_mut()?.pose(mesh, part)
    }

    pub fn add_material(&mut self, material: &Material) -> Result<usize> {
        self.device.make_current()?;
        let scene = self.scene.as_mut().ok_or_else(no_scene)?;
        scene.add_material(&self.device, material)
    }

    pub fn set_material(&mut self, id: usize, material: &Material) -> Result<()> {
        self.device.make_current()?;
        let scene = self.scene.as_mut().ok_or_else(no_scene)?;
        scene.set_material(&self.device, id, material)
    }

    pub fn roll(&mut self, radians: f32) {
        self.roll = radians;
    }

    pub fn add_surface_shader(&mut self, shader: &SurfaceShader) -> Result<usize> {
        if usize::from(self.surface_shaders) == MOST_SURFACE_SHADERS {
            return Err(Error::new("raster.limit", "too many surface shaders"));
        }
        self.device.make_current()?;
        self.device.add_surface_shader(shader)?;
        self.surface_shaders += 1;
        Ok(usize::from(self.surface_shaders) - 1)
    }

    pub fn dress(&mut self, material: usize, shader: Option<usize>, values: [f32; 8]) -> Result<()> {
        let shader = shader.map_or(0, |shader| shader + 1);
        if shader > usize::from(self.surface_shaders) {
            return Err(Error::new("raster.shader", "unknown surface shader"));
        }
        self.device.make_current()?;
        let scene = self.scene.as_mut().ok_or_else(no_scene)?;
        scene.dress(&self.device, material, shader as u8, values)
    }

    pub fn set_lamp(&mut self, lamp: usize, look: &Lamp) -> Result<()> {
        self.scene.as_mut().ok_or_else(no_scene)?.lamps.set(lamp, look)
    }

    pub fn paint_board(&mut self, index: usize, canvas: &Canvas) -> Result<()> {
        self.device.make_current()?;
        self.boards.paint(&self.device, index, canvas)
    }

    pub fn place_board(&mut self, index: usize, board: Option<Board>) -> Result<()> {
        self.boards.place(index, board)
    }

    pub fn burst(&mut self, burst: &Burst) -> Result<()> {
        self.scene.as_mut().ok_or_else(no_scene)?.particles.burst(burst)
    }

    pub fn set_particle_kind(&mut self, kind: usize, look: &ParticleKind) -> Result<()> {
        let scene = self.scene.as_mut().ok_or_else(no_scene)?;
        scene.check_model(look)?;
        scene.particles.set_kind(kind, look)
    }

    pub fn add_decal(&mut self, decal: &Decal) -> Result<usize> {
        self.scene.as_mut().ok_or_else(no_scene)?.add_decal(decal)
    }

    pub fn set_decal(&mut self, decal: usize, opacity: f32) -> Result<()> {
        let scene = self.scene.as_mut().ok_or_else(no_scene)?;
        scene.decals.fade(decal, opacity)
    }

    pub fn remove_decal(&mut self, decal: usize) -> Result<()> {
        self.scene.as_mut().ok_or_else(no_scene)?.decals.remove(decal)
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
            textures: scene.map_or(0, |scene| scene.materials.texture_bytes)
                + self.sky.bytes()
                + self.boards.bytes(),
            geometry: scene.map_or(0, Scene::buffer_bytes)
                + copies
                + self.soil.as_ref().map_or(0, Soil::bytes),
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

    pub fn stand_in_layers(&mut self) -> Result<[HostLayer; 2]> {
        self.device.make_current()?;
        self.device.stand_in_layers()
    }

    pub fn read_layer(&mut self, layer: HostLayer) -> Result<Vec<u8>> {
        self.device.make_current()?;
        self.device.read_layer(layer)
    }

    pub fn read_picture(&self) -> Result<Vec<u8>> {
        self.device.make_current()?;
        self.device.read_picture()
    }
}

impl FrameStats {
    fn count<B: Backend>(&mut self, scene: &Scene<B>, views: usize) {
        for view in 0..views {
            for layer in [Layer::Solid, Layer::Water, Layer::Veil, Layer::Glass] {
                if view > 0 && layer != Layer::Solid {
                    continue;
                }
                for batch in scene.batches(view, layer) {
                    self.draws += 1;
                    self.triangles += u64::from(batch.part.indices / 3) * u64::from(batch.count);
                }
            }
            let seen = scene.world.seen(view);
            if view == 0 {
                self.instances = seen;
            } else {
                self.shadow_instances += seen;
            }
        }
    }
}
