#[path = "../../thrust-gl/examples/support/planets.rs"]
mod planets;
mod support;

use planets::{SUN, shots, system};
use support::{SIZE, Stage, Timing, colored, floor};
use thrust_core::math::{Affine3A, Quat, Vec3, vec3};
use thrust_core::world::Origin;
use thrust_core::{Error, Result};
use thrust_render::{
    Globe, Instance, InstanceId, MeshId, Motion, Ring, SceneDesc, Settings, Space, Visibility,
};

const FIELD: f64 = support::FIELD as f64;
const MOST_ERROR: f64 = 0.01;
const EDGE: f64 = 2.0;
const SETTLE: u32 = 48;

fn station() -> SceneDesc {
    let guided = |mesh, transform| Instance {
        mesh,
        transform,
        visibility: Visibility::Solid,
        motion: Motion::Guided,
    };
    SceneDesc {
        materials: vec![colored([0.13, 0.16, 0.055], 0.95), colored([0.8, 0.3, 0.1], 0.4)],
        meshes: vec![floor(0, 900.0), support::cube(1)],
        instances: vec![
            guided(MeshId(1), Affine3A::IDENTITY),
            guided(MeshId(0), Affine3A::IDENTITY),
        ],
        ..SceneDesc::default()
    }
}

fn wide(pixels: &[u8]) -> f64 {
    let row = SIZE[1] as usize / 2 * SIZE[0] as usize;
    let bright = |x: usize| {
        let pixel = &pixels[(row + x) * 4..][..3];
        f64::from(*pixel.iter().max().unwrap_or(&0)) / 255.0
    };
    let peak = (0..SIZE[0] as usize).map(bright).fold(0.0, f64::max);
    let low = bright(8);
    (0..SIZE[0] as usize)
        .filter(|x| bright(*x) > (peak + low) * 0.5)
        .count() as f64
}

fn main() -> Result<()> {
    let mut stage = Stage::new("space")?;
    stage.load(&station())?;
    let globes = system();
    let mut wrong = false;
    for shot in shots(&globes) {
        let origin = Origin::near(shot.eye);
        let space = |globes: &[Globe], air| Space {
            globes: globes.to_vec(),
            star: SUN,
            air,
        };
        stage.renderer.set_origin(origin);
        stage
            .renderer
            .set_space(&mut stage.gpu, Some(&space(&globes, shot.air)))?;
        stage.eye = origin.local(shot.eye);
        let forward = shot.target.normalize().as_vec3();
        stage.target = stage.eye + forward;
        stage.rewind();
        let side = forward.cross(Vec3::Y).normalize_or(Vec3::X);
        let on_ground = shot.air > 0.0;
        let lower = if on_ground { forward.y * 14.0 + 0.8 } else { 4.4 };
        let place = stage.eye + forward * 14.0 + side * 8.0 - Vec3::Y * lower;
        let turn = Quat::from_rotation_y(0.6);
        let cube = Affine3A::from_scale_rotation_translation(vec3(2.0, 2.0, 2.0), turn, place);
        stage.renderer.guide(InstanceId(0), Some(cube));
        let ground = Affine3A::from_translation(stage.eye - Vec3::Y * 1.8);
        stage.renderer.guide(InstanceId(1), on_ground.then_some(ground));
        (0..SETTLE).try_for_each(|_| stage.draw(None))?;
        stage.picture(shot.name)?;
        if std::env::args().any(|argument| argument == "--measure") {
            let mut timing = Timing::default();
            (0..120).try_for_each(|_| stage.draw(Some(&mut timing)))?;
            println!("{}", shot.name);
            timing.report(&["compose", "sky"]);
        }
        let Some(index) = shot.measured else { continue };
        let scale = f64::from(SIZE[1]) * 0.5 / (FIELD * 0.5).tan();
        let expected = globes[index].angle(shot.eye).tan() * scale * 2.0;
        let mut shining = globes.clone();
        shining[index].glow = Vec3::splat(2.0);
        shining.iter_mut().for_each(|globe| globe.air_depth = 0.0);
        let settings = stage.renderer.settings();
        let plain = Settings {
            lens_flare: false,
            ..settings
        };
        stage.renderer.apply(&mut stage.gpu, plain)?;
        stage
            .renderer
            .set_space(&mut stage.gpu, Some(&space(&shining, 0.0)))?;
        stage.rewind();
        (0..SETTLE).try_for_each(|_| stage.draw(None))?;
        let found = wide(&stage.picture("size")?);
        stage.renderer.apply(&mut stage.gpu, settings)?;
        println!(
            "{}: {expected:.1} pixels wide by f64, {found:.1} in the picture",
            shot.name
        );
        if (found - expected).abs() > EDGE + expected * MOST_ERROR {
            wrong = true;
        }
    }
    if wrong {
        return Err(Error::new("space.size", "a globe has a wrong size"));
    }
    stage.finish()
}
