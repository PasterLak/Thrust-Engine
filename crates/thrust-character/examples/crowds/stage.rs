use std::path::{Path, PathBuf};
use std::sync::Arc;
use thrust_asset::{AssetStore, save_png};
use thrust_core::math::{Affine3A, Vec3};
use thrust_core::{Error, Result};
use thrust_gpu::{BufferId, BufferKind, Gpu, GpuConfig};
use thrust_platform::{GlConfig, GlContext, GlFlavor};
use thrust_scene::{Environment, InstanceId, SceneDesc, SceneHost, View};

pub const SIZE: [u32; 2] = [1280, 720];
pub const FIELD: f32 = 0.9;
const TINT: [u8; 4] = [128; 4];

pub struct Cost {
    pub waited: f32,
    pub gpu: f32,
}

pub type Parts = Vec<(&'static str, f32)>;

pub trait Stage {
    fn load(&mut self, desc: &SceneDesc) -> Result<()>;
    fn guise(&mut self, guise: usize, fresh: bool, fill: &mut dyn FnMut(&mut [Affine3A], &mut [f32]));
    fn actor(&mut self, instance: usize, place: Affine3A, fill: &mut dyn FnMut(&mut [Affine3A]));
    fn wear(&mut self, member: usize, guise: Option<usize>, place: &Affine3A);
    fn draw(&mut self, view: &View, parts: &mut Parts) -> Result<Cost>;
    fn picture(&mut self, view: &View, name: &str) -> Result<Vec<u8>>;
    fn megabytes(&self) -> f32;
    fn problems(&self) -> Result<u32>;
}

pub struct Traced {
    gpu: Gpu,
    renderer: thrust_render::Renderer,
    readback: BufferId,
    store: Arc<AssetStore>,
    folder: PathBuf,
}

pub struct Drawn {
    renderer: thrust_gl::Renderer,
    store: Arc<AssetStore>,
    folder: PathBuf,
}

fn environment() -> Environment {
    Environment {
        hour: 10.0,
        cloud_cover: 0.15,
        wind: 0.0,
        mist: 0.0,
        ..Environment::default()
    }
}

pub fn view(eye: Vec3, target: Vec3, time: f32, delta: f32, reset: bool) -> View {
    View {
        eye,
        forward: (target - eye).normalize(),
        vertical_fov: FIELD,
        time,
        delta,
        reset,
        debug: 0,
    }
}

impl Traced {
    pub fn new(folder: &Path, validation: bool) -> Result<Self> {
        let store = Arc::new(AssetStore::folder(folder, folder));
        let mut gpu = Gpu::new(GpuConfig { validation }, None::<&thrust_platform::Window>)?;
        let config = thrust_render::RendererConfig {
            output: SIZE,
            target_milliseconds: 100.0,
            fixed_scale: Some(1.0),
        };
        Ok(Self {
            renderer: thrust_render::Renderer::new(&mut gpu, &config, &store)?,
            readback: gpu.create_buffer(u64::from(SIZE[0] * SIZE[1] * 4), BufferKind::Readback)?,
            gpu,
            store,
            folder: folder.to_owned(),
        })
    }
}

impl Stage for Traced {
    fn load(&mut self, desc: &SceneDesc) -> Result<()> {
        self.renderer
            .load_scene(&mut self.gpu, desc, &self.store)
            .map(|_| ())
    }

    fn guise(&mut self, guise: usize, fresh: bool, fill: &mut dyn FnMut(&mut [Affine3A], &mut [f32])) {
        if let Some(actor) = self.renderer.guise(guise, fresh) {
            fill(actor.bones, actor.morphs);
        }
    }

    fn actor(&mut self, instance: usize, place: Affine3A, fill: &mut dyn FnMut(&mut [Affine3A])) {
        self.renderer.guide(InstanceId(instance), Some(place));
        if let Some(actor) = self.renderer.actor(InstanceId(instance)) {
            fill(actor.bones);
        }
    }

    fn wear(&mut self, member: usize, guise: Option<usize>, place: &Affine3A) {
        if let Some(mut crowd) = self.renderer.crowd() {
            match guise {
                Some(guise) => crowd.wear(member, guise, place, TINT),
                None => crowd.hide(member),
            }
        }
    }

    fn draw(&mut self, view: &View, parts: &mut Parts) -> Result<Cost> {
        self.renderer
            .render(&mut self.gpu, view, &environment())?
            .submit()?;
        let stats = self.renderer.stats();
        parts.clear();
        parts.extend(stats.passes.iter().map(|pass| (pass.name, pass.milliseconds)));
        Ok(Cost {
            waited: stats.wait_milliseconds,
            gpu: stats.passes.iter().map(|pass| pass.milliseconds).sum(),
        })
    }

    fn picture(&mut self, view: &View, name: &str) -> Result<Vec<u8>> {
        let mut commands = self.renderer.render(&mut self.gpu, view, &environment())?;
        commands.copy_to_buffer(self.renderer.screen(), self.readback)?;
        commands.submit()?;
        self.gpu.wait_idle()?;
        let pixels = self.gpu.read(self.readback, (SIZE[0] * SIZE[1] * 4) as usize)?;
        save_png(&self.folder.join(format!("{name}.png")), SIZE, &pixels)?;
        Ok(pixels)
    }

    fn megabytes(&self) -> f32 {
        self.gpu.reserved_memory() as f32 / 1048576.0
    }

    fn problems(&self) -> Result<u32> {
        Ok(self.gpu.validation_messages())
    }
}

impl Drawn {
    pub fn new(folder: &Path, debug: bool) -> Result<Self> {
        let context = GlContext::offscreen(GlConfig {
            flavor: GlFlavor::Desktop,
            debug,
            vertical_sync: false,
        })?;
        let config = thrust_gl::RendererConfig {
            output: SIZE,
            quality: thrust_gl::Quality::default(),
            coding: None,
        };
        Ok(Self {
            renderer: thrust_gl::Renderer::new(context, &config)?,
            store: Arc::new(AssetStore::folder(folder, folder)),
            folder: folder.to_owned(),
        })
    }
}

impl Stage for Drawn {
    fn load(&mut self, desc: &SceneDesc) -> Result<()> {
        self.renderer.load_scene(desc, &self.store).map(|_| ())
    }

    fn guise(&mut self, guise: usize, fresh: bool, fill: &mut dyn FnMut(&mut [Affine3A], &mut [f32])) {
        if let Some(actor) = self.renderer.guise(guise, fresh) {
            fill(actor.bones, actor.morphs);
        }
    }

    fn actor(&mut self, instance: usize, place: Affine3A, fill: &mut dyn FnMut(&mut [Affine3A])) {
        self.renderer.guide(InstanceId(instance), Some(place));
        if let Some(actor) = self.renderer.actor(InstanceId(instance)) {
            fill(actor.bones);
        }
    }

    fn wear(&mut self, member: usize, guise: Option<usize>, place: &Affine3A) {
        if let Some(mut crowd) = self.renderer.crowd() {
            match guise {
                Some(guise) => crowd.wear(member, guise, place, TINT),
                None => crowd.hide(member),
            }
        }
    }

    fn draw(&mut self, view: &View, _: &mut Parts) -> Result<Cost> {
        self.renderer.render(view, &environment())?;
        let stats = self.renderer.stats();
        Ok(Cost {
            waited: 0.0,
            gpu: stats.gpu_milliseconds.unwrap_or(0.0),
        })
    }

    fn picture(&mut self, view: &View, name: &str) -> Result<Vec<u8>> {
        self.renderer.render(view, &environment())?;
        let pixels = self.renderer.read_picture()?;
        save_png(&self.folder.join(format!("{name}.png")), SIZE, &pixels)?;
        Ok(pixels)
    }

    fn megabytes(&self) -> f32 {
        let memory = self.renderer.memory();
        (memory.textures + memory.geometry + memory.targets) as f32 / 1048576.0
    }

    fn problems(&self) -> Result<u32> {
        self.renderer.problems()
    }
}

pub fn failed(text: &str) -> Error {
    Error::new("crowds", text.to_owned())
}
