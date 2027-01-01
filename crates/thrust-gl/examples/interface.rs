#[path = "support/menu.rs"]
mod menu;

use menu::{ICON, Menu, icon};
use std::path::PathBuf;
use std::time::Instant;
use thrust_asset::{AssetStore, save_png};
use thrust_core::{Error, Result};
use thrust_counting::allocations;
use thrust_gl::{Painter, SceneDesc};
use thrust_gpu::{BufferId, BufferKind, Gpu, GpuConfig};
use thrust_platform::{Flow, GlConfig, GlContext, GlFlavor, Host, Input, MENU_BUTTONS, Window, WindowConfig};
use thrust_render::{Environment, Renderer, RendererConfig, View, picture_id};
use thrust_ui::{Look, PictureId, Screen};

const SIZE: [u32; 2] = [1280, 720];
const FRAMES: u32 = 600;
const LIMIT: f32 = 6.0;

fn wide(size: [u32; 2]) -> [f32; 2] {
    size.map(|side| side as f32)
}

fn font() -> Result<Vec<u8>> {
    thrust_platform::system_font().ok_or_else(|| Error::new("interface.font", "no system font"))
}

fn icons(painter: &mut Painter) -> Result<Vec<PictureId>> {
    (0..4)
        .map(|kind| painter.add_picture([ICON; 2], &icon(kind)))
        .collect()
}

fn background(painter: &mut Painter, [width, height]: [f32; 2]) {
    painter.begin();
    painter.rect([0.0, 0.0, width, height], [96, 116, 140, 255]);
}

struct Traced {
    gpu: Gpu,
    renderer: Renderer,
    readback: BufferId,
    icons: Vec<PictureId>,
}

impl Traced {
    fn new(font: &[u8]) -> Result<Self> {
        let store = std::sync::Arc::new(AssetStore::folder(&folder()?, &folder()?));
        let validation = std::env::args().any(|word| word == "--validation");
        let mut gpu = Gpu::new(GpuConfig { validation }, None::<&Window>)?;
        let config = RendererConfig {
            output: SIZE,
            target_milliseconds: 100.0,
            fixed_scale: Some(1.0),
        };
        let mut renderer = Renderer::new(&mut gpu, &config, &store)?;
        renderer.load_scene(&mut gpu, &SceneDesc::default(), &store)?;
        renderer.sheet().add_font(font)?;
        let icons = (0..4).map(|kind| {
            let image = renderer.load_picture(&mut gpu, [ICON; 2], &icon(kind))?;
            Ok(picture_id(image))
        });
        let icons = icons.collect::<Result<_>>()?;
        let readback = gpu.create_buffer(u64::from(SIZE[0] * SIZE[1] * 4), BufferKind::Readback)?;
        Ok(Self {
            gpu,
            renderer,
            readback,
            icons,
        })
    }

    fn picture(&mut self, menu: &mut Menu) -> Result<Vec<u8>> {
        menu.icons.clone_from(&self.icons);
        for frame in 0..30 {
            let sheet = self.renderer.sheet();
            sheet.rect([0.0, 0.0, SIZE[0] as f32, SIZE[1] as f32], [96, 116, 140, 255]);
            menu.show(sheet, wide(SIZE));
            let view = View {
                eye: thrust_core::math::Vec3::Y,
                forward: thrust_core::math::Vec3::NEG_Z,
                time: 0.0,
                debug: 0,
                vertical_fov: 0.9,
                delta: 1.0 / 60.0,
                reset: frame == 0,
            };
            let mut commands = self
                .renderer
                .render(&mut self.gpu, &view, &Environment::default())?;
            commands.copy_to_buffer(self.renderer.screen(), self.readback)?;
            commands.submit()?;
        }
        self.gpu.wait_idle()?;
        let pixels = self.gpu.read(self.readback, (SIZE[0] * SIZE[1] * 4) as usize)?;
        Ok(pixels.to_vec())
    }
}

fn folder() -> Result<PathBuf> {
    let folder = PathBuf::from(".cache/interface");
    std::fs::create_dir_all(&folder).map_err(Error::wrap("interface.folder", "create"))?;
    Ok(folder)
}

type Page = (&'static str, fn(&mut Menu));

fn pages() -> [Page; 11] {
    [
        ("game", |menu| menu.memory.focus("settings", "Quality")),
        ("sound", |menu| menu.turn(1)),
        ("saves", |menu| menu.turn(2)),
        ("bag", |menu| menu.turn(3)),
        ("tools", |menu| menu.turn(4)),
        ("light", |menu| {
            menu.look = 1;
            menu.turn(4);
        }),
        ("question", Menu::ask),
        ("keys", |menu| menu.turn(5)),
        ("data", |menu| menu.turn(6)),
        ("windows", |menu| menu.windows = true),
        ("wheel", |menu| menu.wheel = true),
    ]
}

fn difference(a: &[u8], b: &[u8]) -> f32 {
    let sum: u64 = a.iter().zip(b).map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
    sum as f32 / a.len() as f32
}

fn proof() -> Result<()> {
    let font = font()?;
    let context = GlContext::offscreen(GlConfig {
        flavor: GlFlavor::Desktop,
        debug: true,
        vertical_sync: false,
    })?;
    let mut painter = Painter::new(context, font.clone(), 8192)?;
    let icons = icons(&mut painter)?;
    let mut drawn = Vec::new();
    for (name, prepare) in pages() {
        let mut menu = Menu::default();
        prepare(&mut menu);
        menu.icons.clone_from(&icons);
        for _ in 0..90 {
            background(&mut painter, wide(SIZE));
            menu.show(&mut painter, wide(SIZE));
        }
        let (before, start) = (allocations(), Instant::now());
        for _ in 0..FRAMES {
            background(&mut painter, wide(SIZE));
            menu.show(&mut painter, wide(SIZE));
        }
        let time = start.elapsed().as_secs_f32() * 1e6 / FRAMES as f32;
        let made = allocations() - before;
        println!("{name}: {time:.1} µs a frame, {made} allocations in {FRAMES} frames");
        if made > 0 || painter.lost() > 0 || !menu.memory.is_settled() {
            return Err(Error::new("interface.steady", format!("{name} does not rest")));
        }
        let picture = painter.picture(SIZE)?;
        save_png(&folder()?.join(format!("{name}-gl.png")), SIZE, &picture)?;
        drawn.push(picture);
    }
    println!("OpenGL problems: {}", painter.problems());
    drop(painter);
    let mut traced = Traced::new(&font)?;
    for ((name, prepare), drawn) in pages().into_iter().zip(&drawn) {
        let mut menu = Menu::default();
        prepare(&mut menu);
        let picture = traced.picture(&mut menu)?;
        save_png(&folder()?.join(format!("{name}-vulkan.png")), SIZE, &picture)?;
        let away = difference(drawn, &picture);
        println!("{name}: mean difference of both renderers {away:.2} of 255");
        if away > LIMIT {
            return Err(Error::new("interface.picture", format!("{name} differs")));
        }
    }
    println!("Vulkan validation messages: {}", traced.gpu.validation_messages());
    Ok(())
}

#[derive(Default)]
struct Game {
    painter: Option<Painter>,
    menu: Menu,
    before: Option<Instant>,
}

impl Host for Game {
    fn start(&mut self, window: &Window) -> Result<()> {
        let config = GlConfig {
            flavor: GlFlavor::Desktop,
            debug: false,
            vertical_sync: true,
        };
        let context = GlContext::for_window(window, config)?;
        let mut painter = Painter::new(context, font()?, 8192)?;
        self.menu.icons = icons(&mut painter)?;
        self.painter = Some(painter);
        Ok(())
    }

    fn buttons(&self) -> &thrust_platform::Layout {
        MENU_BUTTONS
    }

    fn frame(&mut self, window: &Window, input: &Input) -> Result<Flow> {
        let Some(painter) = &mut self.painter else {
            return Ok(Flow::Exit);
        };
        let now = Instant::now();
        let before = self.before.replace(now).unwrap_or(now);
        let size = window.size();
        let delta = (now - before).as_secs_f32();
        self.menu.input.read(input, wide(size), delta);
        background(painter, wide(size));
        let look = Look::for_screen(&Screen::of(window, self.menu.input.finger));
        self.menu.show_in(painter, &look, wide(size));
        window.write_at(self.menu.memory.writing_at());
        if let Some(text) = self.menu.memory.copied() {
            thrust_platform::set_clipboard(&text);
        }
        painter.present(size)?;
        Ok(if self.menu.leaves {
            Flow::Exit
        } else {
            Flow::Continue
        })
    }
}

fn main() -> Result<()> {
    if std::env::args().any(|word| word == "--try") {
        return proof();
    }
    let config = WindowConfig {
        title: "Thrust interface".into(),
        width: SIZE[0],
        height: SIZE[1],
    };
    thrust_platform::run(config, &mut Game::default())
}
