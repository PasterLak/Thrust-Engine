mod bending;
mod drawing;
mod effects;
mod ground;
mod hosting;

use crate::backdrops::Shown;
use crate::backend::{Backend, Limits};
use crate::boards::Boards;
use crate::cascades::{Eye, Shadows};
use crate::crowd::Crowd;
use crate::effects::Effects;
use crate::frame::FrameCopy;
use crate::globes::Globes;
use crate::glyphs::SIDE;
use crate::lamp_shadows::LampShadows;
use crate::materials::Layer;
use crate::painter::Painter;
use crate::probe::Probe;
use crate::quality::Quality;
use crate::scene::{COPIES, Scene};
use crate::sky::SkyLight;
use crate::soil::Soil;
use crate::splats::Clouds;
use thrust_asset::{AssetStore, TextureCoding};
use thrust_core::world::Origin;
use thrust_core::{Error, HostLayer, MemoryKind, MemoryReport, Result, ScaleController, ScaleLimits};
use thrust_scene::{Actor, Film, MOST_SURFACE_SHADERS, OwnAir, Studio, SurfaceShader};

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
    clouds: Clouds<B>,
    origin: Origin,
    globes: Globes<B>,
    soil: Option<Soil<B>>,
    surface_shaders: u8,
    roll: f32,
    effects: Effects,
    backdrop: Option<Shown<B>>,
    own_air: Option<OwnAir>,
    before: Option<Eye>,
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
            clouds: Clouds::new(),
            origin: Origin::default(),
            globes: Globes::new(&device)?,
            soil: None,
            surface_shaders: 0,
            roll: 0.0,
            effects: Effects::default(),
            backdrop: None,
            own_air: None,
            before: None,
            scale: controller(&limits, &quality),
            shadows: Shadows::new(),
            lamp_shadows: LampShadows::new(0),
            probe: Probe::default(),
            quality,
            device,
        })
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

    pub fn guise(&mut self, guise: usize, _fresh: bool) -> Option<Actor<'_>> {
        self.scene.as_mut()?.actors.guise(guise)
    }

    pub fn crowd(&mut self) -> Option<Crowd<'_, B>> {
        self.scene.as_mut().map(Crowd::new)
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

    pub fn film_board(&mut self, index: usize, film: Option<&Film>) -> Result<()> {
        if film.is_some() && !self.device.limits().films {
            return Err(Error::new(
                "render.board",
                "this renderer has no cameras on boards",
            ));
        }
        self.device.make_current()?;
        self.boards.film(&self.device, index, film)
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
                + self
                    .backdrop
                    .as_ref()
                    .map_or(0, |shown| B::texture_bytes(&shown.texture))
                + self.boards.bytes()
                + self.clouds.bytes(),
            geometry: scene.map_or(0, Scene::buffer_bytes)
                + copies
                + self.soil.as_ref().map_or(0, Soil::bytes),
            targets: self.device.target_bytes(),
        }
    }

    pub fn report(&self, report: &mut MemoryReport) {
        let memory = self.memory();
        report.add("textures", MemoryKind::Vram, memory.textures);
        report.add("geometry", MemoryKind::Vram, memory.geometry);
        report.add("targets", MemoryKind::Vram, memory.targets);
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

    pub fn painter(&self, font: Vec<u8>, quads: usize) -> Result<Painter<B::Canvas>> {
        self.device.make_current()?;
        Painter::on(self.device.canvas(SIDE, quads)?, font, quads)
    }

    pub fn paint(&mut self, painter: &mut Painter<B::Canvas>) -> Result<()> {
        self.device.make_current()?;
        let (canvas, quads) = painter.drawn();
        self.device.paint_over(canvas, quads)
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
