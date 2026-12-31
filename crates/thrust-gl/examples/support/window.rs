use super::scene::{shots, village, write_textures};
use super::{asked, cache};
use std::sync::Arc;
use std::time::Instant;
use thrust_asset::AssetStore;
use thrust_core::Result;
use thrust_platform::{Flow, Host, Input, Window, WindowConfig};
use thrust_raster::{Backend, Effects, Quality, Renderer, RendererConfig, SceneHost, View};

struct Game<B: Backend> {
    context: fn(&Window) -> Result<B::Context>,
    renderer: Option<Renderer<B>>,
    start: Instant,
    frames: Option<u32>,
    drawn: u32,
}

impl<B: Backend> Host for Game<B> {
    fn start(&mut self, window: &Window) -> Result<()> {
        let folder = cache("gl-village")?;
        write_textures(&folder)?;
        let context = (self.context)(window)?;
        let effects = asked("--effects");
        let config = RendererConfig {
            output: window.size(),
            quality: if effects {
                Quality {
                    occlusion: true,
                    soft_shadows: true,
                    shafts: 8,
                    motion_blur: 8,
                    ..Quality::desktop()
                }
            } else {
                Quality::phone()
            },
            coding: None,
        };
        let mut renderer = Renderer::new(context, &config)?;
        renderer.load_scene(
            &village(20_000, 600),
            &Arc::new(AssetStore::folder(&folder, &folder)),
        )?;
        if effects {
            renderer.set_effects(Effects {
                occlusion: 1.0,
                sun_radius: 0.03,
                shafts: 0.4,
                motion_blur: 0.5,
                contrast: 1.1,
                ..Effects::default()
            });
        }
        self.renderer = Some(renderer);
        Ok(())
    }

    fn frame(&mut self, window: &Window, _: &Input) -> Result<Flow> {
        let Some(renderer) = &mut self.renderer else {
            return Ok(Flow::Exit);
        };
        let [street, ..] = shots();
        let time = self.start.elapsed().as_secs_f32();
        let view = View {
            eye: street.eye,
            forward: (street.target - street.eye).normalize(),
            vertical_fov: 0.9,
            time,
            delta: 1.0 / 60.0,
            reset: self.drawn == 0,
            debug: 0,
        };
        renderer.resize(window.size())?;
        renderer.render(&view, &street.environment)?;
        renderer.present()?;
        self.drawn += 1;
        if Some(self.drawn) == self.frames {
            println!(
                "{} frames in a window of {:?} in {time:.1} s, problems {}",
                self.drawn,
                window.size(),
                renderer.problems()?
            );
            return Ok(Flow::Exit);
        }
        Ok(Flow::Continue)
    }
}

pub fn run<B: Backend>(title: &str, context: fn(&Window) -> Result<B::Context>) -> Result<()> {
    let frames = std::env::args().nth(1).and_then(|count| count.parse().ok());
    let config = WindowConfig {
        title: title.into(),
        width: 1280,
        height: 720,
    };
    let mut game = Game::<B> {
        context,
        renderer: None,
        start: Instant::now(),
        frames,
        drawn: 0,
    };
    thrust_platform::run(config, &mut game)
}
