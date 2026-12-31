mod support;

use std::sync::Arc;
use std::time::Instant;
use support::{HANDS, folder, leaving, morning, option, placed, scene, side_by_side};
use thrust_asset::{AssetStore, save_png};
use thrust_core::{Error, Result};
use thrust_gl::{Environment, Eyes, InstanceId, Quality, Renderer, RendererConfig, SceneHost};
use thrust_platform::{GlConfig, GlContext, GlFlavor};
use thrust_xr::{Head, Headset, Phase, SimulatedHead};

struct Show {
    renderer: Renderer,
    environment: Environment,
    first: bool,
}

impl Show {
    fn new(context: GlContext, output: [u32; 2]) -> Result<Self> {
        let folder = folder()?;
        let store = Arc::new(AssetStore::folder(&folder, &folder));
        let config = RendererConfig {
            output,
            quality: Quality::desktop(),
            coding: None,
        };
        let mut renderer = Renderer::new(context, &config)?;
        println!("{}", renderer.device_name()?);
        renderer.load_scene(&scene(), &store)?;
        Ok(Self {
            renderer,
            environment: morning(),
            first: true,
        })
    }

    fn view<'a>(&mut self, head: &'a Head) -> Eyes<'a> {
        for (instance, hand) in HANDS.into_iter().zip(&head.hands) {
            self.renderer.guide(InstanceId(instance), hand.grip.map(placed));
        }
        Eyes {
            eyes: &head.eyes,
            time: head.time,
            delta: head.delta,
            reset: std::mem::take(&mut self.first),
        }
    }

    fn finish(&self) -> Result<()> {
        let problems = self.renderer.problems()?;
        println!("OpenGL problems: {problems}");
        if problems > 0 {
            return Err(Error::new("example.opengl", "OpenGL reported problems"));
        }
        Ok(())
    }
}

fn simulate(debug: bool) -> Result<()> {
    let mut head = SimulatedHead::new(90.0);
    let size = head.eye_size();
    let config = GlConfig {
        flavor: GlFlavor::Desktop,
        debug,
        vertical_sync: false,
    };
    let mut show = Show::new(GlContext::offscreen(config)?, size)?;
    let layers = show.renderer.stand_in_layers()?;
    let (mut processor, mut card, mut count) = (0.0, 0.0, 0);
    for frame in 0..240 {
        let seen = head.wait();
        let view = show.view(&seen);
        let begun = Instant::now();
        show.renderer.render_eyes(&view, &layers, &show.environment)?;
        let spent = begun.elapsed().as_secs_f32() * 1000.0;
        show.renderer.wait_idle()?;
        if frame >= 60 {
            processor += spent;
            card += show.renderer.stats().gpu_milliseconds.unwrap_or(0.0);
            count += 1;
        }
    }
    let [left, right] = [
        show.renderer.read_layer(layers[0])?,
        show.renderer.read_layer(layers[1])?,
    ];
    let path = folder()?.join("classic.png");
    save_png(
        &path,
        [size[0] * 2, size[1]],
        &side_by_side([&left, &right], size[0]),
    )?;
    let count = count as f32;
    println!(
        "simulated headset: {}x{} per eye, processor {:.2} ms, GPU {:.2} ms, {}",
        size[0],
        size[1],
        processor / count,
        card / count,
        path.display()
    );
    show.finish()
}

fn wear(headset: Headset, debug: bool) -> Result<()> {
    let size = headset.eye_size();
    println!("{}, {}x{} per eye", headset.name(), size[0], size[1]);
    let (mut session, context) = headset.start_classic(debug)?;
    let mut show = Show::new(context, size)?;
    let end = option("--seconds");
    let begun = Instant::now();
    let mut frames = 0u32;
    loop {
        if session.poll()? == Phase::Ended {
            break;
        }
        let late = end.is_some_and(|end| begun.elapsed().as_secs_f32() > end);
        let Some(frame) = session.wait()? else {
            if late {
                println!("nothing was shown: is the headset worn?");
                break;
            }
            continue;
        };
        let view = show.view(&frame.head);
        show.renderer
            .render_eyes(&view, &frame.targets, &show.environment)?;
        let hands = frame.head.hands;
        session.finish(frame)?;
        frames += 1;
        if late || leaving(&hands) {
            session.leave()?;
        }
    }
    println!("{frames} frames, {:?}", show.renderer.stats());
    show.finish()
}

fn main() -> Result<()> {
    let wants = |name: &str| std::env::args().any(|argument| argument == name);
    let debug = wants("--validation");
    if wants("--simulate") {
        return simulate(debug);
    }
    match Headset::find("ThrustEngine classic sample") {
        Ok(headset) => wear(headset, debug),
        Err(error) => {
            println!("{}: {}", error.code, error.message);
            println!("add --simulate to draw a picture without a headset");
            Ok(())
        }
    }
}
