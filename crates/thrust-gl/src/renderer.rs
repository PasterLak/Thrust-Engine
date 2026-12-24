use crate::actors::Actor;
use crate::cascades::{Cascade, Eye, cascade, split};
use crate::device::{Attribute, Block, Device, Format, Unit};
use crate::frame::{CASCADES, FrameCopy, FrameData, FrameInput, NEAR};
use crate::lamps::LampData;
use crate::programs::Programs;
use crate::quality::Quality;
use crate::scene::{COPIES, Scene};
use crate::sky::SkyLight;
use crate::targets::{Shadows, Targets};
use crate::texture::Texture;
use crate::world::Moment;
use thrust_asset::{AssetStore, TextureCoding, Vertex};
use thrust_core::math::{Affine3A, Vec3};
use thrust_core::{Error, Result, bytemuck};
use thrust_platform::GlContext;
use thrust_scene::{Environment, Instance, Material, SceneDesc, SceneMesh, SceneStats, View};

const SHADOW_OFFSET: [f32; 2] = [1.6, 2.0];
const SHARPENING: f32 = 0.35;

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
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct MemoryUse {
    pub textures: usize,
    pub geometry: usize,
    pub targets: usize,
}

pub struct Renderer {
    device: Device,
    quality: Quality,
    programs: Programs,
    targets: Targets,
    shadows: Shadows,
    sky: SkyLight,
    copies: Vec<FrameCopy>,
    scene: Option<Scene>,
    index: usize,
    stats: FrameStats,
}

fn no_scene() -> Error {
    Error::new("gl.scene", "load a scene first")
}

fn copies(device: &Device, quality: &Quality) -> Result<Vec<FrameCopy>> {
    let copies = (0..COPIES).map(|_| FrameCopy::new(device, quality.lamp_layers()));
    copies.collect()
}

impl Renderer {
    pub fn new(context: GlContext, config: &RendererConfig) -> Result<Self> {
        let mut device = Device::new(context)?;
        device.choose_coding(config.coding)?;
        let quality = config
            .quality
            .checked(device.can.samples, device.can.largest_texture);
        Ok(Self {
            programs: Programs::new(&device, &quality)?,
            targets: Targets::new(&device, config.output, &quality)?,
            shadows: Shadows::new(&device, &quality)?,
            sky: SkyLight::new(&device)?,
            copies: copies(&device, &quality)?,
            scene: None,
            index: 0,
            stats: FrameStats::default(),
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
        Ok(self.scene.insert(scene).stats)
    }

    pub fn change_quality(&mut self, quality: Quality) -> Result<()> {
        self.device.make_current()?;
        let device = &self.device;
        let quality = quality.checked(device.can.samples, device.can.largest_texture);
        let programs = Programs::new(device, &quality)?;
        let targets = Targets::new(device, self.targets.output, &quality)?;
        let shadows = Shadows::new(device, &quality)?;
        let copies = copies(device, &quality)?;
        if let Some(scene) = self.scene.take() {
            scene.delete(device);
        }
        std::mem::replace(&mut self.programs, programs).delete(device);
        std::mem::replace(&mut self.targets, targets).delete(device);
        std::mem::replace(&mut self.shadows, shadows).delete(device);
        for copy in std::mem::replace(&mut self.copies, copies) {
            copy.delete(device);
        }
        self.quality = quality;
        Ok(())
    }

    pub fn resize(&mut self, output: [u32; 2]) -> Result<()> {
        if output == self.targets.output || output.contains(&0) {
            return Ok(());
        }
        self.device.make_current()?;
        let targets = Targets::new(&self.device, output, &self.quality)?;
        std::mem::replace(&mut self.targets, targets).delete(&self.device);
        Ok(())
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
            targets: self.targets.bytes() + self.shadows.map.bytes,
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
        self.device.wait_idle();
        Ok(())
    }

    pub fn present(&mut self) -> Result<()> {
        self.device.make_current()?;
        self.device.present(self.targets.output)
    }

    pub fn read_picture(&self) -> Result<Vec<u8>> {
        self.device.make_current()?;
        if self.device.has_window() && self.targets.inner != self.targets.output {
            return Err(Error::new(
                "gl.picture",
                "a scaled picture is only kept without a window",
            ));
        }
        let target = match &self.targets.screen {
            Some((target, _)) => target,
            None => self.targets.finished(),
        };
        let pixels = self.device.read_picture(target, self.targets.output);
        self.device.check("read picture")?;
        Ok(pixels)
    }

    pub fn render(&mut self, view: &View, environment: &Environment) -> Result<()> {
        self.device.make_current()?;
        let device = &self.device;
        let scene = self.scene.as_mut().ok_or_else(no_scene)?;
        let sky = environment.sky();
        let exposure = self
            .sky
            .update(device, environment, &sky, view.reset, view.delta)?;
        let [width, height] = self.targets.output.map(|side| side as f32);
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
        let side = self.quality.shadow_side;
        let count = self.quality.shadow_cascades as usize;
        let shaded = sky.light_color.max_element() > 0.0;
        let cascades: [Option<Cascade>; CASCADES] = std::array::from_fn(|index| {
            let edge = |index| split(index, count, 0.5, self.quality.shadow_distance);
            let near = if index == 0 { NEAR } else { edge(index) };
            (index < count && shaded).then(|| cascade(&eye, sky.light, side, near, edge(index + 1)))
        });
        let mut volumes = [eye.volume(); CASCADES + 1];
        let mut views = 1;
        for cascade in cascades.iter().flatten() {
            volumes[views] = cascade.volume;
            views += 1;
        }
        let moment = Moment {
            eye: view.eye,
            time: view.time,
            pixels: self.targets.inner[1] as f32 / (tan * self.quality.smallest_pixels),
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
            cascades: &cascades,
            exposure,
            size: self.targets.inner,
            shadow_side: side,
        });
        device.write_buffer(&copy.frame, 0, bytemuck::bytes_of(&data))?;
        self.stats = FrameStats {
            gpu_milliseconds: device.timer().or(self.stats.gpu_milliseconds),
            ..FrameStats::default()
        };
        if sky.night > 0.0 {
            scene.lamps.assign(&eye, &volumes[0]);
            self.stats.lamps = scene.lamps.shown as u32;
            device.write_buffer(&copy.lamps, 0, bytemuck::bytes_of(&scene.lamps.data))?;
            let [width, height] = copy.cells.size.map(|side| side as usize);
            device.write_texture(&copy.cells, 0, [0, 0, width, height], &scene.lamps.cells)?;
        }
        let list = bytemuck::cast_slice(&scene.world.visible);
        device.write_buffer(&scene.visible[self.index], 0, list)?;

        device.bind_block(Block::Frame, &copy.frame, 0, size_of::<FrameData>());
        device.bind_block(Block::Lamps, &copy.lamps, 0, size_of::<LampData>());
        device.bind_texture(Unit::Sky, self.sky.texture());
        device.bind_texture(Unit::Cells, &copy.cells);
        device.bind_texture(Unit::Instances, scene.world.map());
        scene.actors.bind(device);
        scene.meshes.bind_indices(device);
        device.start_timer();
        device.blend(false);
        let mut pass = Pass {
            device,
            scene,
            programs: &self.programs,
            stats: &mut self.stats,
            copy: self.index,
        };
        device.depth_state(true, true, Some(SHADOW_OFFSET));
        for (layer, target) in self.shadows.layers.iter().enumerate() {
            device.begin(Some(target), [side; 2], false, true);
            if cascades[layer].is_some() {
                pass.draw(layer + 1, Some(layer), false);
            }
        }
        device.bind_texture(Unit::Shadow, &self.shadows.map);
        let targets = &self.targets;
        device.begin(Some(&targets.scene), targets.inner, true, true);
        device.depth_state(true, true, None);
        pass.draw(0, None, false);
        device.depth_state(true, false, None);
        device.use_program(&self.programs.sky);
        device.draw_screen();
        device.blend(true);
        pass.draw(0, None, true);
        device.blend(false);
        finish(device, targets, &self.programs);
        device.stop_timer();
        Ok(())
    }
}

fn finish(device: &Device, targets: &Targets, programs: &Programs) {
    match &targets.resolved {
        Some(resolved) => {
            device.resolve(&targets.scene, resolved, targets.inner);
            device.discard(&targets.scene, true);
        }
        None => device.discard(&targets.scene, false),
    }
    let target = match (&targets.screen, device.has_window()) {
        (Some((target, _)), _) => Some(target),
        (None, true) => None,
        (None, false) => return,
    };
    let scaled = targets.inner != targets.output;
    let texel = |side: u32| 1.0 / side as f32;
    let picture: &Texture = &targets.picture;
    device.depth_state(false, false, None);
    device.begin(target, targets.output, true, false);
    device.use_program(&programs.copy);
    device.set_texel(
        &programs.copy,
        [
            texel(targets.inner[0]),
            texel(targets.inner[1]),
            if scaled { SHARPENING } else { 0.0 },
        ],
    );
    device.bind_texture(Unit::Source, picture);
    device.draw_screen();
}

struct Pass<'a> {
    device: &'a Device,
    scene: &'a Scene,
    programs: &'a Programs,
    stats: &'a mut FrameStats,
    copy: usize,
}

impl Pass<'_> {
    fn draw(&mut self, view: usize, cascade: Option<usize>, water: bool) {
        let (device, scene) = (self.device, self.scene);
        let shadow = cascade.is_some();
        device.without_attributes(0..6);
        let mut look = None;
        let mut material = None;
        for part in scene.meshes.parts.iter().filter(|part| part.look.water == water) {
            let [start, count] = scene.world.group(view, part.mesh as usize);
            if count == 0 || part.indices == 0 {
                continue;
            }
            let program = if shadow {
                self.programs.shadow_of(part.look)
            } else {
                self.programs.of(part.look)
            };
            if look != Some(part.look) {
                look = Some(part.look);
                device.use_program(program);
                if let Some(cascade) = cascade {
                    device.set_cascade(program, cascade);
                }
                if !part.look.skinned {
                    device.without_attributes(4..6);
                }
            }
            let textured = !shadow || part.look.cutout;
            if textured && material != Some(part.material) {
                material = Some(part.material);
                scene.materials.bind(device, part.material as usize, !shadow);
            }
            if part.look.skinned {
                device.set_morphs(program, part.morphs);
            }
            scene.meshes.bind_part(device, part, shadow);
            device.attribute(
                &scene.visible[self.copy],
                &Attribute {
                    slot: 3,
                    count: 1,
                    format: Format::Integer32,
                    stride: 4,
                    offset: start as usize * 4,
                    per_instance: true,
                },
            );
            scene.meshes.draw(device, part, count);
            self.stats.draws += 1;
            self.stats.triangles += u64::from(part.indices / 3) * u64::from(count);
        }
        if shadow {
            self.stats.shadow_instances += scene.world.seen(view);
        } else {
            self.stats.instances = scene.world.seen(view);
        }
    }
}
