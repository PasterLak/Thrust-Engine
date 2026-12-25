mod support;

use support::{Stage, Timing, colored, difference, floor};
use thrust_asset::Mesh;
use thrust_core::math::{Affine3A, I64Vec3, Quat, Vec3, vec3};
use thrust_core::world::Shift;
use thrust_core::{Error, Random, Result};
use thrust_render::{
    Burst, Decal, Impact, Instance, Lamp, Lighting, Motion, ParticleKind, ParticleRoom, SceneDesc, SceneMesh,
    SceneRoom, Settings, Shadows, Visibility,
};

const CELLS: Shift = Shift(I64Vec3::new(2, 0, -1));
const SHIFT_AT: u32 = 40;
const SOON: u32 = 41;
const LATE: u32 = 70;
const CROWD: usize = 100_000;
const MOST_CHANGE: f32 = 0.3;

fn cube(material: usize) -> SceneMesh {
    let mut mesh = Mesh::default();
    for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
        for normal in [axis, -axis] {
            let side = vec3(axis.y, axis.z, axis.x);
            let (u, v) = (side, normal.cross(side));
            let corner = |a: f32, b: f32| ((normal + u * a + v * b) * 0.5).to_array();
            let corners = [
                corner(-1.0, -1.0),
                corner(1.0, -1.0),
                corner(1.0, 1.0),
                corner(-1.0, 1.0),
            ];
            mesh.quad(
                corners,
                [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                normal.to_array(),
            );
        }
    }
    SceneMesh {
        parts: vec![(material, mesh)],
        flexible: false,
    }
}

fn instance(mesh: usize, transform: Affine3A, motion: Motion) -> Instance {
    Instance {
        mesh,
        transform,
        visibility: Visibility::Solid,
        motion,
    }
}

fn turning(frame: u32) -> Affine3A {
    let turn = Quat::from_rotation_y(frame as f32 * 0.03);
    Affine3A::from_scale_rotation_translation(vec3(1.4, 0.5, 0.5), turn, vec3(-1.5, 1.6, 2.0))
}

fn scene(live: bool) -> SceneDesc {
    let mut random = Random::new(7);
    let mut instances = vec![
        instance(0, Affine3A::IDENTITY, Motion::Still),
        instance(1, turning(0), Motion::Guided),
    ];
    instances.extend((0..300).map(|_| {
        let place = vec3(random.unit() * 40.0 - 20.0, 0.0, random.unit() * 40.0 - 34.0);
        let size = Vec3::splat(0.4 + random.unit() * 1.4);
        let turn = Quat::from_rotation_y(random.unit() * 6.0);
        let transform =
            Affine3A::from_scale_rotation_translation(size, turn, place + Vec3::Y * (size.y * 0.5));
        instance(1, transform, Motion::Still)
    }));
    SceneDesc {
        materials: vec![colored([0.5, 0.48, 0.44], 0.7), colored([0.65, 0.4, 0.3], 0.6)],
        meshes: vec![floor(0, 60.0), cube(1)],
        instances,
        lamps: vec![Lamp {
            position: vec3(1.5, 2.5, 3.0),
            radius: 12.0,
            color: vec3(1.0, 0.7, 0.4) * 30.0,
            ..Lamp::default()
        }],
        decals: vec![Decal {
            transform: Affine3A::from_scale_rotation_translation(
                vec3(2.0, 2.0, 1.0),
                Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2),
                vec3(1.0, 0.0, 4.5),
            ),
            material: 1,
            opacity: 0.8,
        }],
        particles: ParticleRoom {
            kinds: vec![ParticleKind {
                color: [vec3(1.0, 0.5, 0.2); 2],
                size: [0.06, 0.03],
                glow: 20.0,
                impact: Impact::Bounce(0.5),
                ..ParticleKind::default()
            }],
            capacity: 4096,
        },
        room: SceneRoom {
            instances: if live { 4 } else { 0 },
            ..SceneRoom::default()
        },
        ..SceneDesc::default()
    }
}

fn fly(stage: &mut Stage, name: &str, live: bool, shifted: bool) -> Result<[Vec<u8>; 2]> {
    stage.load(&scene(live))?;
    (stage.eye, stage.target) = (vec3(0.0, 2.6, 9.0), vec3(0.0, 1.0, 0.0));
    let transform = Affine3A::from_translation(vec3(2.6, 0.5, 4.0));
    if live {
        stage
            .renderer
            .add_instance(&instance(1, transform, Motion::Still))?;
    }
    let mut way = Vec3::ZERO;
    let mut pictures = [Vec::new(), Vec::new()];
    for frame in 0..=LATE {
        if shifted && frame == SHIFT_AT {
            stage.renderer.shift(CELLS);
            way = CELLS.meters();
            stage.eye -= way;
            stage.target -= way;
        }
        let home = Affine3A::from_translation(-way);
        stage.renderer.guide(1, Some(home * turning(frame)));
        stage.renderer.burst(&Burst {
            position: vec3(0.0, 0.5, 3.0) - way,
            direction: Vec3::Y,
            count: 8,
            speed: [2.0, 5.0],
            spread: 0.5,
            life: [0.8, 1.5],
            ..Burst::default()
        })?;
        let name = format!("{name}-{shifted}-{frame}");
        match frame {
            SOON => pictures[0] = stage.picture(&name)?,
            LATE => pictures[1] = stage.picture(&name)?,
            _ => stage.draw(None)?,
        }
    }
    Ok(pictures)
}

fn cost(stage: &mut Stage) -> Result<()> {
    let mut crowd = scene(true);
    let around = crowd.instances.clone();
    let rows = (CROWD / around.len()) as i32;
    crowd.instances.extend((1..rows).flat_map(|row| {
        let aside = Affine3A::from_translation(vec3(0.0, 0.0, -60.0 * row as f32));
        around.iter().skip(2).map(move |one| Instance {
            transform: aside * one.transform,
            ..*one
        })
    }));
    stage.load(&crowd)?;
    for shifted in [false, true] {
        let mut timing = Timing::default();
        for frame in 0..200 {
            let back = if frame % 2 == 0 { 1 } else { -1 };
            let shift = Shift(I64Vec3::X * if shifted { back } else { 0 });
            stage.renderer.shift(shift);
            stage.eye -= shift.meters();
            stage.target -= shift.meters();
            stage.draw(Some(&mut timing))?;
        }
        println!(
            "{} instances, a shift in every frame: {shifted}",
            crowd.instances.len()
        );
        timing.report(&["shift", "tlas"]);
    }
    Ok(())
}

fn main() -> Result<()> {
    if std::env::args().any(|argument| argument == "--measure") {
        let mut stage = Stage::new("moving-origin")?;
        cost(&mut stage)?;
        return stage.finish();
    }
    let traced = Settings::default();
    let mapped = Settings {
        lighting: Lighting::Direct {
            shadows: Shadows::Mapped,
        },
        ..traced
    };
    let mut worst = 0.0f32;
    for (light, settings, live) in [("traced", traced, true), ("mapped", mapped, false)] {
        for (hour, name, snow) in [(11.0, "day", 0.0), (22.0, "night", 0.0), (12.0, "winter", 0.8)] {
            let name = format!("{light}-{name}");
            let run = |shifted: bool| -> Result<[Vec<u8>; 2]> {
                let mut stage = Stage::new("moving-origin")?;
                stage.renderer.apply(&mut stage.gpu, settings)?;
                (stage.environment.hour, stage.environment.snow) = (hour, snow);
                let pictures = fly(&mut stage, &name, live, shifted)?;
                stage.finish()?;
                Ok(pictures)
            };
            let (still, again, moved) = (run(false)?, run(false)?, run(true)?);
            let all = vec![true; still[0].len() / 4];
            let change =
                |other: &[Vec<u8>; 2]| [0, 1].map(|index| difference(&still[index], &other[index], &all));
            let ([soon, late], [noise, later_noise]) = (change(&moved), change(&again));
            println!(
                "{name}: right after {soon:.3}, later {late:.3}, without a shift {noise:.3} and {later_noise:.3}"
            );
            worst = worst.max(soon).max(late);
        }
    }
    if worst > MOST_CHANGE {
        return Err(Error::new("moving_origin.picture", "a shift can be seen"));
    }
    Ok(())
}
