mod support;

use std::time::Instant;
use support::{Stage, colored, single};
use thrust_asset::Mesh;
use thrust_core::math::{Affine3A, Quat, Vec3, vec2, vec3};
use thrust_core::{Error, Result};
use thrust_physics::{BodyDesc, RigidBodies, Shape, Surroundings, SwellDesc};
use thrust_render::{
    Instance, InstanceId, Material, MaterialFlags, MeshId, Motion, SceneDesc, SceneMesh, Splash, Stirrer,
    Visibility,
};

const DELTA: f32 = 1.0 / 60.0;
const FRAMES: usize = 600;
const WIND: f32 = 1.0;
const DEPTH: f32 = 30.0;
const FAR: f32 = 400.0;
const HALVES: [Vec3; 3] = [vec3(1.6, 0.14, 1.1), vec3(0.4, 0.4, 0.4), vec3(1.8, 0.16, 0.16)];
const COUNT: usize = 24;

fn half(index: usize) -> Vec3 {
    HALVES[index % HALVES.len()]
}

fn start(index: usize) -> Affine3A {
    let place = vec3((index % 6) as f32 * 4.4 - 11.0, 0.6, (index / 6) as f32 * -4.6);
    Affine3A::from_rotation_translation(Quat::from_rotation_y(index as f32 * 1.3), place)
}

fn plane(material: usize) -> SceneMesh {
    let corner = |x: f32, z: f32| [x * FAR, 0.0, z * FAR];
    let corners = [
        corner(-1.0, 1.0),
        corner(1.0, 1.0),
        corner(1.0, -1.0),
        corner(-1.0, -1.0),
    ];
    let mut mesh = Mesh::default();
    mesh.quad(corners, [[DEPTH, 0.0]; 4], [0.0, 1.0, 0.0]);
    single(material, mesh)
}

fn scene() -> SceneDesc {
    let mut meshes = vec![plane(0), plane(1)];
    meshes.extend(
        HALVES
            .iter()
            .enumerate()
            .map(|(kind, half)| single(2 + kind, Mesh::cuboid(*half))),
    );
    let mut instances: Vec<Instance> = (0..COUNT)
        .map(|index| Instance {
            mesh: MeshId(2 + index % HALVES.len()),
            transform: start(index),
            visibility: Visibility::Solid,
            motion: Motion::Guided,
        })
        .collect();
    instances.push(Instance::new(MeshId(0), Affine3A::IDENTITY));
    instances.push(Instance::new(
        MeshId(1),
        Affine3A::from_translation(Vec3::Y * -DEPTH),
    ));
    SceneDesc {
        materials: vec![
            Material {
                flags: MaterialFlags::SEA,
                ..colored([0.01, 0.06, 0.08], 0.05)
            },
            colored([0.32, 0.28, 0.2], 0.95),
            colored([0.45, 0.28, 0.14], 0.7),
            colored([0.75, 0.2, 0.08], 0.5),
            colored([0.3, 0.19, 0.1], 0.8),
        ],
        meshes,
        instances,
        ..SceneDesc::default()
    }
}

fn bodies() -> Result<RigidBodies> {
    let mut bodies = RigidBodies::new(0.3, 1.7);
    bodies.surround(Surroundings {
        water: Some(0.0),
        ..Surroundings::default()
    });
    bodies.set_swell(Some(SwellDesc {
        wind: WIND,
        heading: vec2(1.0, 0.0),
        strength: 1.0,
    }));
    for index in 0..COUNT {
        let half = half(index);
        let corner = |corner: usize| {
            let side = |bit: usize| if corner >> bit & 1 == 0 { -1.0 } else { 1.0 };
            half * vec3(side(0), side(1), side(2))
        };
        let shape = Shape::hull((0..8).map(corner))
            .ok_or_else(|| Error::new("swell.shape", "a shape could not be made"))?;
        let (_, rotation, position) = start(index).to_scale_rotation_translation();
        let body = bodies.add(
            &shape,
            BodyDesc {
                rotation,
                position,
                mass: half.element_product() * 8.0 * 550.0,
                friction: 0.5,
                bounce: 0.1,
                drag: 0.0,
                buoyancy: 1.0 / 0.55,
            },
        );
        bodies.release(body, Vec3::ZERO, Vec3::ZERO);
    }
    Ok(bodies)
}

fn main() -> Result<()> {
    let mut stage = Stage::new("swell")?;
    stage.environment.wind = WIND;
    stage.environment.cloud_cover = 0.35;
    stage.environment.hour = 9.0;
    stage.eye = vec3(0.0, 2.6, 9.0);
    stage.target = vec3(0.0, 0.0, -4.0);
    stage.load(&scene())?;
    let mut bodies = bodies()?;
    let mut spent = 0.0;
    for frame in 0..FRAMES {
        let start = Instant::now();
        let renderer = &mut stage.renderer;
        bodies.advance(DELTA, None, |body, place| {
            renderer.guide(InstanceId(body), Some(place));
        });
        spent += start.elapsed().as_secs_f64();
        for dip in bodies.dips() {
            renderer.splash(Splash {
                place: dip.place * vec3(1.0, 0.0, 1.0),
                drift: vec2(dip.speed.x, dip.speed.z) * 0.2,
                strength: (dip.radius.sqrt() * dip.speed.length()).clamp(0.3, 2.2),
            });
        }
        renderer.stir_water(bodies.afloat().map(|dip| Stirrer {
            place: dip.place,
            radius: dip.radius.min(0.5),
        }));
        stage.draw(None)?;
        if [300, 345, FRAMES - 1].contains(&frame) {
            stage.picture(&format!("swell-{frame:03}"))?;
        }
    }
    println!(
        "{COUNT} bodies on waves, physics {:.3} ms a frame",
        spent * 1e3 / FRAMES as f64
    );
    stage.finish()
}
