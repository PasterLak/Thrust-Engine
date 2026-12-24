mod support;

use std::time::Instant;
use support::cache;
use support::scene::{shots, village, write_textures};
use thrust_asset::AssetStore;
use thrust_core::Result;
use thrust_gl::{Quality, Renderer, RendererConfig, View};
use thrust_platform::{Flow, GlConfig, GlContext, GlFlavor, Host, Input, Window, WindowConfig, run};

struct Game {
    renderer: Option<Renderer>,
    start: Instant,
    frames: Option<u32>,
    drawn: u32,
}

impl Host for Game {
    fn start(&mut self, window: &Window) -> Result<()> {
        let folder = cache("gl-village")?;
        write_textures(&folder)?;
        let context = GlContext::for_window(
            window,
            GlConfig {
                flavor: GlFlavor::Desktop,
                debug: self.frames.is_some(),
                vertical_sync: true,
            },
        )?;
        let config = RendererConfig {
            output: window.size(),
            quality: Quality::phone(),
            coding: None,
        };
        let mut renderer = Renderer::new(context, &config)?;
        renderer.load_scene(&village(20_000, 600), &AssetStore::folder(&folder, &folder))?;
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
                "{} frames in a window, problems {}",
                self.drawn,
                renderer.problems()?
            );
            return Ok(Flow::Exit);
        }
        Ok(Flow::Continue)
    }
}

fn main() -> Result<()> {
    let frames = std::env::args().nth(1).and_then(|count| count.parse().ok());
    let config = WindowConfig {
        title: "Thrust OpenGL".into(),
        width: 1280,
        height: 720,
    };
    let mut game = Game {
        renderer: None,
        start: Instant::now(),
        frames,
        drawn: 0,
    };
    run(config, &mut game)
}
