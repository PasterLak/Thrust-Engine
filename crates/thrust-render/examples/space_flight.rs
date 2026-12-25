#[path = "../../thrust-gl/examples/support/planets.rs"]
#[allow(dead_code)]
mod planets;
#[path = "support/shown.rs"]
mod shown;

use planets::{SUN, system};
use shown::{FIELD, Shown, asked, facing, number};
use std::sync::Arc;
use std::time::Instant;
use thrust_asset::Mesh;
use thrust_core::math::{DQuat, DVec3, Quat, Vec3, vec3};
use thrust_core::world::{Origin, Place};
use thrust_core::{Error, Result};
use thrust_platform::{Flow, Host, Input, Key, Window, WindowConfig};
use thrust_render::{
    Environment, Globe, Ground, Instance, Material, Motion, Relief, Ring, Rough, SceneDesc, SceneMesh, Space,
    Visibility,
};

const PATCHES: usize = 1024;
const EYE: f64 = 1.8;
const LOW: f64 = 40_000.0;
const MOST_TILT: f64 = 0.03;
const EARTH: usize = 3;
const MOUSE: f32 = 0.0022;
const NAMES: [&str; 10] = [
    "Sun", "Mercury", "Venus", "Earth", "Moon", "Mars", "Jupiter", "Saturn", "Uranus", "Neptune",
];
const PULLS: [f64; 10] = [274.0, 3.7, 8.87, 9.81, 1.62, 3.71, 24.8, 10.4, 8.7, 11.15];
const VISITS: [Key; 10] = [
    Key::Digit0,
    Key::Preset1,
    Key::Preset2,
    Key::Preset3,
    Key::Preset4,
    Key::Preset5,
    Key::Preset6,
    Key::Digit7,
    Key::Digit8,
    Key::Digit9,
];

struct Flight {
    globes: Vec<Globe>,
    grounds: Vec<Option<Ground>>,
    eye: Place,
    facing: Quat,
    throttle: Vec3,
    boost: f64,
    speed: f64,
    walking: bool,
    standing: bool,
    fall: f64,
    near: usize,
    height: f64,
    air: f32,
    laid: Option<usize>,
    cut: bool,
}

fn grounds(globes: &[Globe]) -> Vec<Option<Ground>> {
    let dry = |index: usize, seed, low: Vec3, high: Vec3, rock: Vec3, peak: Vec3| Rough {
        low,
        high,
        rock,
        peak,
        ..Rough::moon(globes[index].radius, seed)
    };
    let gray = |index: usize, seed| Rough::moon(globes[index].radius, seed);
    let relief = |index| match index {
        1 => Some(gray(index, 7)),
        2 => Some(dry(
            index,
            5,
            vec3(0.42, 0.3, 0.16),
            vec3(0.55, 0.42, 0.24),
            vec3(0.3, 0.22, 0.14),
            vec3(0.62, 0.5, 0.32),
        )),
        EARTH => Some(Rough::earth(globes[index].radius, 11)),
        4 => Some(gray(index, 4)),
        5 => Some(dry(
            index,
            9,
            vec3(0.24, 0.1, 0.045),
            vec3(0.42, 0.2, 0.1),
            vec3(0.26, 0.13, 0.08),
            vec3(0.55, 0.36, 0.25),
        )),
        _ => None,
    };
    let ground = |index| {
        relief(index).map(|relief| Ground {
            patches: PATCHES,
            ..Ground::new(index, Arc::new(relief) as Arc<dyn Relief>)
        })
    };
    (0..globes.len()).map(ground).collect()
}

impl Flight {
    fn new() -> Self {
        let globes = system();
        let mut flight = Self {
            grounds: grounds(&globes),
            globes,
            eye: Place::CENTER,
            facing: Quat::IDENTITY,
            throttle: Vec3::ZERO,
            boost: 1.0,
            speed: 0.0,
            walking: false,
            standing: false,
            fall: 0.0,
            near: EARTH,
            height: 0.0,
            air: 0.0,
            laid: None,
            cut: true,
        };
        flight.visit(EARTH);
        flight
    }

    fn visit(&mut self, index: usize) {
        let globe = self.globes[index];
        let sunward = (self.globes[SUN].place - globe.place).normalize_or(DVec3::Z);
        let way = (DQuat::from_rotation_y(0.7) * sunward + DVec3::Y * 0.3).normalize();
        let widest = globe.ring.map_or(globe.radius, |ring| ring.outer);
        self.eye = globe.place + way * (widest * 3.2);
        self.facing = facing(-way.as_vec3(), Vec3::Y);
        (self.throttle, self.boost) = (Vec3::ZERO, 1.0);
        (self.walking, self.standing, self.cut) = (false, false, true);
        self.look_around();
    }

    fn look_around(&mut self) {
        let height = |index: &usize| self.globes[*index].seen(self.eye).height;
        self.near = (0..self.globes.len())
            .min_by(|a, b| height(a).total_cmp(&height(b)))
            .unwrap_or(0);
        self.height = height(&self.near);
        if self.height < LOW
            && self.tilt() < MOST_TILT * 2.0
            && let Some(ground) = &self.grounds[self.near]
        {
            self.height = -ground.above(&self.globes[self.near], self.eye);
        }
    }

    fn up(&self) -> DVec3 {
        (self.eye - self.globes[self.near].place).normalize_or(DVec3::Y)
    }

    fn tilt(&self) -> f64 {
        self.up().angle_between(DVec3::Y)
    }

    fn turn_space(&mut self) {
        let turn = DQuat::from_rotation_arc(self.up(), DVec3::Y);
        let middle = self.globes[self.near].place;
        self.eye = middle + turn * (self.eye - middle);
        self.facing = (turn.as_quat() * self.facing).normalize();
        for globe in &mut self.globes {
            globe.place = middle + turn * (globe.place - middle);
            globe.turn = (turn * globe.turn.as_dquat()).as_quat().normalize();
        }
        self.cut = true;
    }

    fn turn(&mut self, input: &Input, delta: f32) {
        let [x, y] = input.look.map(|value| -value * MOUSE);
        let level = self.walking || self.height < self.globes[self.near].radius * 0.05;
        let up = self.up().as_vec3();
        if !level {
            let roll = input.axis(Key::Interact, Key::TurnLeft) * delta * 1.2;
            let turn = Quat::from_rotation_y(x) * Quat::from_rotation_x(y) * Quat::from_rotation_z(roll);
            self.facing = (self.facing * turn).normalize();
            return;
        }
        let forward = Quat::from_axis_angle(up, x) * (self.facing * Vec3::NEG_Z);
        let rise = forward.dot(up).clamp(-1.0, 1.0).asin();
        let raised = (rise + y).clamp(-1.5, 1.5);
        let flat = (forward - up * forward.dot(up)).normalize_or(self.facing * Vec3::Y);
        let wanted = facing(flat * raised.cos() + up * raised.sin(), up);
        self.facing = self.facing.slerp(wanted, (delta * 12.0).min(1.0)).normalize();
        if self.walking {
            self.facing = wanted;
        }
    }

    fn fly(&mut self, input: &Input, delta: f32) {
        let wish = vec3(
            input.axis(Key::Left, Key::Right),
            input.axis(Key::Crouch, Key::Up) - f32::from(u8::from(input.held(Key::Down))),
            input.axis(Key::Forward, Key::Back),
        );
        self.throttle += (wish.clamp_length_max(1.0) - self.throttle) * (delta * 5.0).min(1.0);
        self.boost = (self.boost * 1.25_f64.powf(f64::from(input.scroll))).clamp(0.05, 20.0);
        let sprint = if input.held(Key::Sprint) { 3.0 } else { 1.0 };
        let pace = (self.height * 0.7).max(6.0) * self.boost * sprint;
        let way = (self.facing * self.throttle).as_dvec3() * pace;
        self.speed = way.length();
        self.eye += way * f64::from(delta);
        self.look_around();
        let least = if self.grounds[self.near].is_some() {
            EYE
        } else {
            self.globes[self.near].radius * 0.03
        };
        if self.height < least {
            let up = self.up();
            self.eye += up * (least - self.height);
            self.height = least;
        }
    }

    fn walk(&mut self, input: &Input, delta: f32) {
        let up = self.up();
        let side = self.facing.as_dquat() * DVec3::X;
        let ahead = up.cross(side).normalize_or(DVec3::NEG_Z);
        let wish = side * f64::from(input.axis(Key::Left, Key::Right))
            + ahead * f64::from(input.axis(Key::Back, Key::Forward));
        let pace = if input.held(Key::Sprint) { 18.0 } else { 5.0 };
        let step = f64::from(delta);
        if self.standing && input.pressed(Key::Up) {
            (self.fall, self.standing) = (4.5, false);
        }
        self.fall -= PULLS[self.near] * step;
        let way = wish.clamp_length_max(1.0) * pace + up * self.fall;
        self.eye += way * step;
        self.speed = way.length();
        self.look_around();
        let near = if self.standing { EYE + 0.4 } else { EYE };
        self.standing = self.height <= near;
        if self.standing {
            self.eye += up * (EYE - self.height);
            (self.height, self.fall) = (EYE, 0.0);
        }
    }

    fn step(&mut self, input: &Input, delta: f32) {
        if let Some(index) = VISITS.iter().position(|key| input.pressed(*key)) {
            self.visit(index);
        }
        if input.pressed(Key::Fly) && self.grounds[self.near].is_some() && self.height < LOW {
            self.walking = !self.walking;
            (self.fall, self.standing) = (0.0, false);
        }
        self.turn(input, delta);
        if self.walking {
            self.walk(input, delta);
        } else {
            self.fly(input, delta);
        }
        let solid = self.grounds[self.near].is_some();
        if solid && self.height < LOW && self.tilt() > MOST_TILT {
            self.turn_space();
            self.look_around();
        }
    }

    fn show(&mut self, shown: &mut Shown) -> Result<Vec3> {
        let cut = std::mem::take(&mut self.cut);
        let origin = shown.renderer.origin();
        let away = origin.way(self.eye);
        if cut || away.length() > 1.0e5 {
            shown.renderer.set_origin(Origin::near(self.eye));
            shown.reset |= cut;
        } else if let Some(shift) = shown.renderer.origin().follow(away.as_vec3()) {
            shown.renderer.shift(shift);
        }
        let air = if self.near == EARTH {
            (-(self.height / 16_000.0).powi(2)).exp() as f32
        } else {
            0.0
        };
        if cut || (air - self.air).abs() > 0.002 {
            self.air = air;
            shown.renderer.set_space(
                &mut shown.gpu,
                Some(&Space {
                    globes: self.globes.clone(),
                    star: SUN,
                    air,
                }),
            )?;
        }
        let ground = self.grounds[self.near].as_ref();
        let ground = ground.filter(|_| self.height < self.globes[self.near].radius * 3.0);
        let wanted = ground.map(|ground| ground.globe);
        let eye = shown.renderer.origin().local(self.eye);
        if cut || wanted != self.laid {
            self.laid = wanted;
            shown.renderer.set_ground(ground)?;
            shown.renderer.finish_ground(&mut shown.gpu, eye)?;
        }
        Ok(eye)
    }

    fn label(&self, shown: &mut Shown) {
        let [wide, high] = shown.size.map(|size| size as f32);
        let scale = high * 0.5 / (FIELD * 0.5).tan();
        for (index, globe) in self.globes.iter().enumerate() {
            let seen = globe.seen(self.eye);
            let hidden = self.globes.iter().enumerate().any(|(other, cover)| {
                let before = cover.seen(self.eye);
                let along = seen.toward.dot(before.toward);
                let miss = before.distance * (1.0 - along * along).max(0.0).sqrt();
                other != index && along > 0.0 && miss < cover.radius && before.distance < seen.distance
            });
            let way = self.facing.inverse() * seen.toward.as_vec3();
            if hidden || way.z > -0.05 || (index == self.near && self.height < globe.radius) {
                continue;
            }
            let size = (globe.radius / seen.distance) as f32 * scale;
            let place = [
                wide * 0.5 - way.x / way.z * scale + size.min(high) * 0.7 + 8.0,
                high * 0.5 + way.y / way.z * scale + 5.0,
            ];
            shown.write(
                &format!("{}  {}", NAMES[index], far(seen.height)),
                place,
                13.0,
                170,
            );
        }
    }

    fn frame(
        &mut self,
        shown: &mut Shown,
        window: Option<&Window>,
        input: &Input,
        delta: f32,
        words: bool,
    ) -> Result<()> {
        self.step(input, delta);
        let eye = self.show(shown)?;
        if words {
            if self.air < 0.5 {
                self.label(shown);
            }
            let state = format!(
                "{}   height {}   speed {}/s",
                NAMES[self.near],
                far(self.height),
                far(self.speed)
            );
            let help = if self.walking {
                "WASD walk   Shift run   Space jump   F fly   1-9, 0 worlds   F11 full screen"
            } else {
                "WASD fly   Space, C up and down   Q, E roll   Shift, wheel faster   F walk near ground   1-9, 0 worlds"
            };
            let start = if input.captured {
                ""
            } else {
                "Click to look around with the mouse. Esc frees it, Esc again quits"
            };
            shown.lines(&[&state, help, start]);
        }
        let environment = Environment {
            cloud_cover: 0.35,
            ..Environment::default()
        };
        shown.draw(window, (eye, self.facing), &environment, delta)
    }
}

fn far(meters: f64) -> String {
    match meters.abs() {
        size if size < 1000.0 => format!("{meters:.0} m"),
        size if size < 1.0e6 => format!("{:.1} km", meters / 1.0e3),
        size if size < 1.0e9 => format!("{:.0} thousand km", meters / 1.0e6),
        _ => format!("{:.1} million km", meters / 1.0e9),
    }
}

fn scene() -> SceneDesc {
    let mut mesh = Mesh::default();
    let corners = [[0.0, 0.0, 0.0], [0.1, 0.0, 0.0], [0.1, 0.1, 0.0], [0.0, 0.1, 0.0]];
    mesh.quad(corners, [[0.0; 2]; 4], [0.0, 0.0, 1.0]);
    SceneDesc {
        materials: vec![Material::default()],
        meshes: vec![SceneMesh {
            parts: vec![(0, mesh)],
            flexible: false,
        }],
        instances: vec![Instance {
            mesh: 0,
            transform: thrust_core::math::Affine3A::IDENTITY,
            visibility: Visibility::Solid,
            motion: Motion::Guided,
        }],
        ground_patches: PATCHES,
        ..SceneDesc::default()
    }
}

struct Game {
    flight: Flight,
    shown: Option<Shown>,
    last: Instant,
    drawn: u32,
}

impl Host for Game {
    fn start(&mut self, window: &Window) -> Result<()> {
        let mut shown = Shown::new(Some(window), "space-flight", &scene())?;
        shown.renderer.guide(0, None);
        self.shown = Some(shown);
        self.last = Instant::now();
        Ok(())
    }

    fn frame(&mut self, window: &Window, input: &Input) -> Result<Flow> {
        let Some(shown) = &mut self.shown else {
            return Ok(Flow::Exit);
        };
        if !shown.follow(window)? {
            return Ok(Flow::Continue);
        }
        let delta = self.last.elapsed().as_secs_f32().min(0.05);
        self.last = Instant::now();
        self.flight.frame(shown, Some(window), input, delta, true)?;
        self.drawn += 1;
        if number("--frames=") == Some(self.drawn) {
            shown.finish()?;
            return Ok(Flow::Exit);
        }
        Ok(Flow::Continue)
    }
}

fn check() -> Result<()> {
    let delta = 1.0 / 60.0;
    let mut flight = Flight::new();
    let mut shown = Shown::new(None, "space-flight", &scene())?;
    shown.renderer.guide(0, None);
    let idle = Input::default();
    let only = number("--part=");
    for (index, name) in NAMES.iter().enumerate() {
        if only.is_some_and(|only| only != index as u32 / 3) {
            continue;
        }
        flight.visit(index);
        (0..12).try_for_each(|_| flight.frame(&mut shown, None, &idle, delta, true))?;
        shown.save(name)?;
        if flight.grounds[index].is_none() {
            continue;
        }
        let mut ahead = Input::default();
        ahead.set(Key::Forward, true);
        let mut frames = 0;
        while flight.height > 900.0 && frames < 3000 {
            flight.frame(&mut shown, None, &ahead, delta, true)?;
            ahead.end_frame();
            frames += 1;
        }
        flight.facing = facing(flight.facing * Vec3::Y, flight.up().as_vec3());
        (0..30).try_for_each(|_| flight.frame(&mut shown, None, &idle, delta, true))?;
        shown.save(&format!("{name}-low"))?;
        ahead.set(Key::Fly, true);
        let mut steps = 0;
        while steps < 120 {
            flight.frame(&mut shown, None, &ahead, delta, true)?;
            ahead.end_frame();
            steps += u32::from(flight.standing);
        }
        ahead.set(Key::Forward, false);
        (0..30).try_for_each(|_| flight.frame(&mut shown, None, &ahead, delta, true))?;
        shown.save(&format!("{name}-ground"))?;
        println!(
            "{name}: low after {frames} frames, height on foot {:.2} m, tilt {:.4}",
            flight.height,
            flight.tilt()
        );
        if !flight.standing || (flight.height - EYE).abs() > 0.05 || flight.tilt() > MOST_TILT * 1.1 {
            return Err(Error::new("flight.landing", "the landing went wrong"));
        }
    }
    shown.finish()
}

fn main() -> Result<()> {
    if asked("--check") {
        return check();
    }
    let config = WindowConfig {
        title: "Thrust space flight".into(),
        width: 1600,
        height: 900,
    };
    let mut game = Game {
        flight: Flight::new(),
        shown: None,
        last: Instant::now(),
        drawn: 0,
    };
    thrust_platform::run(config, &mut game)
}
