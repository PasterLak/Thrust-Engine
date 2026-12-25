#[path = "support/shown.rs"]
mod shown;
mod support;

use shown::{Shown, asked, facing, number};
use std::time::Instant;
use support::{ball, block, colored, floor, place, single};
use thrust_core::math::{Quat, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_platform::{Flow, Host, Input, Key, Window, WindowConfig};
use thrust_render::{Environment, Lamp, SceneDesc, SceneRoom, SmokeDesc, SmokeSource};

const DELTA: f32 = 1.0 / 60.0;
const FROZEN: usize = 160;
const LONGEST: usize = 1400;
const LONG: f32 = 1.0 / 30.0;
const STILL: SmokeSource = SmokeSource {
    place: Vec3::ZERO,
    radius: 0.35,
    velocity: Vec3::Y,
    smoke: 0.0,
    heat: 0.0,
    fuel: 0.0,
};
const CHIMNEY: SmokeSource = SmokeSource {
    place: vec3(-2.2, 0.35, 0.0),
    velocity: vec3(0.0, 1.6, 0.0),
    smoke: 45.0,
    heat: 7.0,
    ..STILL
};
const FIRE: SmokeSource = SmokeSource {
    place: vec3(1.6, 0.3, 0.3),
    radius: 0.55,
    velocity: vec3(0.0, 1.2, 0.0),
    heat: 4.0,
    fuel: 16.0,
    ..STILL
};
const BLAST: SmokeSource = SmokeSource {
    place: vec3(0.2, 0.6, 1.0),
    radius: 0.75,
    velocity: vec3(0.0, 2.0, 0.0),
    smoke: 8.0,
    heat: 50.0,
    fuel: 140.0,
};
const BLAST_SECONDS: f32 = 0.1;
const BLAST_FADES: f32 = 4.0;
const FLAME: Vec3 = vec3(1.0, 0.45, 0.13);

fn scene() -> SceneDesc {
    let still = |mesh, x, y, z| place(mesh, vec3(x, y, z));
    SceneDesc {
        materials: vec![
            colored([0.3, 0.3, 0.29], 0.8),
            colored([0.5, 0.22, 0.12], 0.7),
            colored([0.16, 0.27, 0.42], 0.5),
        ],
        meshes: vec![
            floor(0, 40.0),
            single(1, block(vec3(0.75, 0.08, 0.75))),
            single(2, block(vec3(0.15, 1.2, 1.6))),
            single(2, ball(48, 0.0)),
        ],
        instances: vec![
            place(0, Vec3::ZERO),
            still(1, -2.2, 1.9, 0.0),
            still(2, 3.4, 1.2, 0.0),
            still(3, -0.3, 1.0, -1.6),
        ],
        room: SceneRoom {
            lamps: 2,
            ..SceneRoom::default()
        },
        ..SceneDesc::default()
    }
}

struct Game {
    shown: Option<Shown>,
    smoke: usize,
    on: [bool; 2],
    blast: f32,
    lamps: [usize; 2],
    flash: f32,
    time: f32,
    view: [f32; 2],
    last: Instant,
    drawn: u32,
}

impl Game {
    fn new() -> Self {
        Self {
            shown: None,
            smoke: 0,
            on: [true; 2],
            blast: 0.0,
            lamps: [0; 2],
            flash: 0.0,
            time: 0.0,
            view: [0.25, -0.12],
            last: Instant::now(),
            drawn: 0,
        }
    }

    fn open(&mut self, window: Option<&Window>) -> Result<Shown> {
        let mut shown = Shown::new(window, "smoke", &scene())?;
        let desc = SmokeDesc {
            low: vec3(-4.0, -0.1, -2.6),
            cells: [96, 72, 64],
            cell: 0.0833,
            ..SmokeDesc::default()
        };
        self.smoke = shown.renderer.add_smoke(&mut shown.gpu, &desc)?;
        for lamp in &mut self.lamps {
            *lamp = shown.renderer.add_lamp(&Lamp::default())?;
        }
        Ok(shown)
    }

    fn light(&mut self, shown: &mut Shown, delta: f32) -> Result<()> {
        self.time += delta;
        self.flash *= (-delta * BLAST_FADES).exp();
        let flicker = 1.0 + 0.2 * (self.time * 17.0).sin() + 0.15 * (self.time * 29.0).sin();
        let fire = if self.on[1] { 40.0 * flicker } else { 0.0 };
        let glows = [
            (FIRE.place + Vec3::Y * 0.7, fire),
            (BLAST.place + Vec3::Y, self.flash * 900.0),
        ];
        for (lamp, (position, power)) in self.lamps.into_iter().zip(glows) {
            let look = Lamp {
                position,
                radius: 14.0,
                color: FLAME * power,
                bulb: 0.3,
                ..Lamp::default()
            };
            shown.renderer.set_lamp(lamp, &look)?;
        }
        Ok(())
    }

    fn play(&mut self, shown: &mut Shown, window: Option<&Window>, input: &Input, delta: f32) -> Result<()> {
        for (on, key) in self.on.iter_mut().zip([Key::Preset1, Key::Preset2]) {
            *on ^= input.pressed(key);
        }
        if input.pressed(Key::Up) {
            (self.blast, self.flash) = (BLAST_SECONDS, 1.0);
        }
        self.blast -= delta;
        let sources = [
            self.on[0].then_some(CHIMNEY),
            self.on[1].then_some(FIRE),
            (self.blast > 0.0).then_some(BLAST),
        ];
        let mut fed = [STILL; 3];
        let mut count = 0;
        for source in sources.into_iter().flatten() {
            fed[count] = source;
            count += 1;
        }
        shown.renderer.feed_smoke(self.smoke, &fed[..count])?;
        self.light(shown, delta)?;
        self.view[0] -= input.look[0] * 0.003;
        self.view[1] = (self.view[1] - input.look[1] * 0.003).clamp(-1.2, 0.1);
        let turn = Quat::from_rotation_y(self.view[0]) * Quat::from_rotation_x(self.view[1]);
        let middle = vec3(0.0, 2.2, 0.0);
        let mut eye = middle + turn * (Vec3::Z * 9.0);
        eye.y = eye.y.max(0.3);
        if window.is_some() {
            shown.lines(&[
                "1 smoke   2 fire   Space explosion   mouse looks around   F11 full screen   Esc quit",
            ]);
        }
        let environment = Environment {
            hour: 15.5,
            cloud_cover: 0.2,
            wind: 0.1,
            ..Environment::default()
        };
        let look = facing((middle - eye).normalize(), Vec3::Y);
        shown.draw(window, (eye, look), &environment, delta)
    }
}

impl Host for Game {
    fn start(&mut self, window: &Window) -> Result<()> {
        self.shown = Some(self.open(Some(window))?);
        self.last = Instant::now();
        Ok(())
    }

    fn frame(&mut self, window: &Window, input: &Input) -> Result<Flow> {
        let Some(mut shown) = self.shown.take() else {
            return Ok(Flow::Exit);
        };
        let delta = self.last.elapsed().as_secs_f32().min(0.05);
        self.last = Instant::now();
        if shown.follow(window)? {
            self.play(&mut shown, Some(window), input, delta)?;
            self.drawn += 1;
        }
        let done = number("--frames=") == Some(self.drawn);
        if done {
            shown.finish()?;
        }
        self.shown = Some(shown);
        Ok(if done { Flow::Exit } else { Flow::Continue })
    }
}

fn report(shown: &Shown, name: &str) {
    let stats = shown.renderer.stats();
    let sum = |wanted: &str| -> f32 {
        let passes = stats.passes.iter().filter(|pass| pass.name == wanted);
        passes.map(|pass| pass.milliseconds).sum()
    };
    println!(
        "{name}: smoke {:.2} ms, compose {:.2} ms, lighting {:.2} ms, frame {:.2} ms",
        sum("smoke"),
        sum("compose"),
        sum("lighting"),
        stats.gpu_milliseconds
    );
}

fn check() -> Result<()> {
    let mut game = Game::new();
    game.on = [false; 2];
    let mut shown = game.open(None)?;
    let mut input = Input::default();
    let run = |game: &mut Game, shown: &mut Shown, input: &mut Input, frames: usize| -> Result<()> {
        let delta = match frames {
            FROZEN => 0.0,
            LONGEST => LONG,
            _ => DELTA,
        };
        for _ in 0..frames {
            game.play(shown, None, input, delta)?;
            input.end_frame();
        }
        Ok(())
    };
    run(&mut game, &mut shown, &mut input, 60)?;
    let empty = shown.save("empty")?;
    report(&shown, "no smoke");
    game.on = [true; 2];
    for (name, frames) in [("start", 45), ("rising", 90), ("steady", 240)] {
        run(&mut game, &mut shown, &mut input, frames)?;
        shown.save(name)?;
        report(&shown, name);
    }
    run(&mut game, &mut shown, &mut input, FROZEN)?;
    shown.save("live")?;
    shown.renderer.trace_paths(true);
    run(&mut game, &mut shown, &mut input, FROZEN)?;
    shown.save("paths")?;
    shown.renderer.trace_paths(false);
    run(&mut game, &mut shown, &mut input, FROZEN)?;
    shown.save("again")?;
    game.on = [false; 2];
    run(&mut game, &mut shown, &mut input, 200)?;
    input.set(Key::Up, true);
    for (name, frames) in [("blast", 8), ("ball", 16), ("cloud", 50), ("late", 120)] {
        run(&mut game, &mut shown, &mut input, frames)?;
        input.set(Key::Up, false);
        shown.save(name)?;
        report(&shown, name);
    }
    run(&mut game, &mut shown, &mut input, LONGEST)?;
    let left = shown.save("gone")?;
    report(&shown, "gone");
    if (left - empty).abs() > 0.01 {
        return Err(Error::new("smoke.left", "smoke does not fade away"));
    }
    shown.finish()
}

fn main() -> Result<()> {
    if asked("--check") {
        return check();
    }
    let config = WindowConfig {
        title: "Thrust smoke".into(),
        width: 1600,
        height: 900,
    };
    thrust_platform::run(config, &mut Game::new())
}
