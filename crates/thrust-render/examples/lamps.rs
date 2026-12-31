mod support;

use support::{Stage, Timing, colored, floor};
use thrust_asset::{LightProfile, Mesh};
use thrust_core::math::{Affine3A, Quat, Vec3, vec3};
use thrust_core::{Error, Random, Result};
use thrust_render::{
    Instance, Lamp, LampId, Material, MaterialFlags, MaterialId, MeshId, Panel, SceneDesc, SceneMesh,
    SceneRoom, Spot,
};

const SAMPLES: usize = 128;

fn cube(material: usize) -> SceneMesh {
    let mut mesh = Mesh::default();
    for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
        for side in [-1.0, 1.0] {
            let normal = axis * side;
            let (u, v) = (
                vec3(axis.y, axis.z, axis.x),
                normal.cross(vec3(axis.y, axis.z, axis.x)),
            );
            let corner = |a: f32, b: f32| ((normal + u * a + v * b) * 0.5).to_array();
            mesh.quad(
                [
                    corner(-1.0, -1.0),
                    corner(1.0, -1.0),
                    corner(1.0, 1.0),
                    corner(-1.0, 1.0),
                ],
                [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                normal.to_array(),
            );
        }
    }
    SceneMesh::new(MaterialId(material), mesh)
}

fn square(material: usize) -> SceneMesh {
    let mut mesh = floor(material, 0.5);
    mesh.parts[0].0 = MaterialId(material);
    mesh
}

fn still(mesh: usize, scale: Vec3, position: Vec3) -> Instance {
    Instance::new(
        MeshId(mesh),
        Affine3A::from_scale_rotation_translation(scale, Quat::IDENTITY, position),
    )
}

fn room() -> SceneDesc {
    let wall = |scale: Vec3, position: Vec3| still(1, scale, position);
    SceneDesc {
        materials: vec![
            colored([0.6; 3], 0.9),
            colored([0.6; 3], 0.9),
            Material {
                emissive: 6.0,
                flags: MaterialFlags::LIGHT,
                ..colored([1.0, 0.8, 0.6], 1.0)
            },
        ],
        meshes: vec![floor(0, 40.0), cube(1), square(2), cube(2)],
        instances: vec![
            still(0, Vec3::ONE, Vec3::ZERO),
            wall(vec3(8.0, 0.2, 8.0), vec3(0.0, 4.1, 0.0)),
            wall(vec3(8.0, 4.0, 0.2), vec3(0.0, 2.0, -4.0)),
            wall(vec3(0.2, 4.0, 8.0), vec3(-4.0, 2.0, 0.0)),
            wall(vec3(0.2, 4.0, 8.0), vec3(4.0, 2.0, 0.0)),
            wall(vec3(8.0, 4.0, 0.2), vec3(0.0, 2.0, 7.9)),
            wall(vec3(0.2, 4.0, 4.0), vec3(-4.0, 2.0, 6.0)),
            wall(vec3(0.2, 4.0, 4.0), vec3(4.0, 2.0, 6.0)),
            wall(vec3(8.0, 0.2, 4.0), vec3(0.0, 4.1, 6.0)),
            wall(Vec3::ONE, vec3(-1.2, 0.5, -0.8)),
            wall(vec3(0.6, 1.8, 0.6), vec3(1.3, 0.9, -1.6)),
        ],
        ..SceneDesc::default()
    }
}

fn mean(pixels: &[u8]) -> f32 {
    let sum: u64 = pixels
        .chunks(4)
        .flat_map(|pixel| &pixel[..3])
        .map(|value| u64::from(*value))
        .sum();
    sum as f32 / (pixels.len() / 4 * 3) as f32
}

fn gap(a: &[u8], b: &[u8]) -> f32 {
    let everywhere = vec![true; a.len() / 4];
    support::difference(a, b, &everywhere)
}

fn traced(stage: &mut Stage, name: &str) -> Result<Vec<u8>> {
    stage.renderer.trace_paths(true);
    for _ in 0..SAMPLES {
        stage.draw(None)?;
    }
    let picture = stage.picture(&format!("{name}-paths"))?;
    stage.renderer.trace_paths(false);
    Ok(picture)
}

fn both(stage: &mut Stage, name: &str, desc: &SceneDesc) -> Result<Vec<u8>> {
    stage.load(desc)?;
    for _ in 0..100 {
        stage.draw(None)?;
    }
    let quick = stage.picture(name)?;
    let exact = traced(stage, name)?;
    let apart = gap(&quick, &exact);
    println!(
        "{name}: brightness {:.1} real time, {:.1} path traced, mean difference {:.2}",
        mean(&quick),
        mean(&exact),
        apart
    );
    Ok(exact)
}

fn pictures(stage: &mut Stage) -> Result<()> {
    let above = vec3(0.0, 3.97, 0.5);
    let bulb = Lamp {
        position: above,
        radius: 30.0,
        color: vec3(9.0, 7.2, 5.4),
        ..Lamp::default()
    };
    let spot = Spot {
        direction: -Vec3::Y,
        up: Vec3::Z,
        inner: 0.5,
        outer: 0.7,
        cookie: None,
    };
    let panel = Panel {
        direction: -Vec3::Y,
        up: Vec3::Z,
        size: [1.5, 1.5],
    };
    let radiance = vec3(1.0, 0.8, 0.6) * 6.0;
    let lamps = [
        ("point", bulb),
        (
            "spot",
            Lamp {
                spot: Some(spot),
                ..bulb
            },
        ),
        (
            "profile",
            Lamp {
                profile: Some(0),
                ..bulb
            },
        ),
        (
            "panel",
            Lamp {
                panel: Some(panel),
                color: radiance * (1.5 * 1.5 / std::f32::consts::PI),
                clearance: 0.01,
                ..bulb
            },
        ),
    ];
    let mut panel_picture = Vec::new();
    for (name, lamp) in lamps {
        let mut desc = room();
        desc.lamps.push(lamp);
        desc.profiles.push(LightProfile::from_shape(|down, turn| {
            (1.0 - down / 80.0).max(0.0) * (0.6 + 0.4 * (turn * 4.0).to_radians().cos())
        }));
        let exact = both(stage, name, &desc)?;
        if mean(&exact) < 10.0 {
            return Err(Error::new(
                "lamps.dark",
                format!("the {name} lamp gives no light"),
            ));
        }
        panel_picture = exact;
    }
    let mut desc = room();
    desc.instances.push(still(2, vec3(1.5, 1.0, 1.5), above));
    let mesh_picture = both(stage, "mesh", &desc)?;
    let half = panel_picture.len() / 2;
    let apart = gap(&panel_picture[half..], &mesh_picture[half..]);
    println!("a glowing square against a panel lamp: mean difference {apart:.2}");
    if apart > 4.0 {
        return Err(Error::new(
            "lamps.mesh",
            "a glowing mesh and an equal panel lamp disagree",
        ));
    }
    let mut desc = room();
    desc.instances
        .push(still(3, vec3(0.3, 1.2, 0.3), vec3(0.2, 1.4, 0.4)));
    both(stage, "tube", &desc).map(|_| ())
}

fn many(stage: &mut Stage) -> Result<()> {
    stage.eye = vec3(0.0, 7.0, 30.0);
    stage.target = vec3(0.0, 0.0, -10.0);
    stage.environment.hour = 0.0;
    let mut random = Random::new(11);
    let mut results = Vec::new();
    for count in [10, 1000] {
        let mut desc = SceneDesc {
            materials: vec![colored([0.5; 3], 0.8), colored([0.6; 3], 0.8)],
            meshes: vec![floor(0, 80.0), cube(1)],
            instances: vec![still(0, Vec3::ONE, Vec3::ZERO)],
            room: SceneRoom {
                lamps: 8,
                ..SceneRoom::default()
            },
            ..SceneDesc::default()
        };
        let mut spot = || vec3(random.range(-60.0, 60.0), 0.0, random.range(-80.0, 25.0));
        desc.instances
            .extend((0..400).map(|_| still(1, vec3(1.0, 2.0, 1.0), spot() + Vec3::Y)));
        desc.lamps.extend((0..count).map(|index| {
            let tint = [vec3(8.0, 3.0, 1.0), vec3(1.0, 4.0, 8.0), vec3(3.0, 7.0, 2.0)][index % 3];
            Lamp {
                position: spot() + Vec3::Y * 2.5,
                radius: 7.0,
                color: tint,
                ..Lamp::default()
            }
        }));
        stage.load(&desc)?;
        for moving in [false, true] {
            let mut timing = Timing::default();
            for frame in 0..160 {
                if moving {
                    for (index, lamp) in desc.lamps.iter().enumerate() {
                        let lift = (frame as f32 * 0.05 + index as f32).sin() * 0.5;
                        let lamp = Lamp {
                            position: lamp.position + Vec3::Y * lift,
                            ..*lamp
                        };
                        stage.renderer.set_lamp(LampId(index), &lamp)?;
                    }
                }
                stage.draw((frame >= 40).then_some(&mut timing))?;
            }
            println!("{count} lamps, {}", if moving { "all moving" } else { "still" });
            timing.report(&["lighting", "fog", "compose"]);
            results.push(timing.passes.iter().map(|(_, sum)| sum).sum::<f32>() / timing.frames as f32);
        }
        let before = stage.picture(&format!("many-{count}"))?;
        let extra = Lamp {
            position: vec3(0.0, 3.0, 18.0),
            radius: 12.0,
            color: Vec3::splat(40.0),
            ..Lamp::default()
        };
        let lamp = stage.renderer.add_lamp(&extra)?;
        for _ in 0..40 {
            stage.draw(None)?;
        }
        let with = stage.picture(&format!("many-{count}-added"))?;
        let area = support::changed(&before, &with, 24);
        let share = area.iter().filter(|changed| **changed).count() as f32 / area.len() as f32;
        println!("an added lamp changes {:.0} % of the picture", share * 100.0);
        if share < 0.05 {
            return Err(Error::new("lamps.added", "an added lamp gives no light"));
        }
        stage.renderer.remove_lamp(lamp)?;
        if stage.renderer.remove_lamp(lamp).is_ok() {
            return Err(Error::new("lamps.id", "a removed lamp was removed again"));
        }
    }
    println!(
        "1000 lamps cost {:.2} times as much as 10",
        results[2] / results[0]
    );
    Ok(())
}

fn crowded(stage: &mut Stage) -> Result<()> {
    stage.eye = vec3(0.0, 7.0, 24.0);
    stage.target = vec3(0.0, 0.0, -6.0);
    stage.environment.hour = 0.0;
    let mut spent = Vec::new();
    for count in [30, 300, 3000] {
        let mut random = Random::new(17);
        let mut desc = SceneDesc {
            materials: vec![colored([0.5; 3], 0.8), colored([0.6; 3], 0.8)],
            meshes: vec![floor(0, 40.0), cube(1)],
            instances: vec![still(0, Vec3::ONE, Vec3::ZERO)],
            ..SceneDesc::default()
        };
        let mut spot = || vec3(random.range(-22.0, 22.0), 0.0, random.range(-30.0, 14.0));
        desc.instances
            .extend((0..120).map(|_| still(1, vec3(1.0, 2.0, 1.0), spot() + Vec3::Y)));
        let share = 700.0 / count as f32;
        desc.lamps.extend((0..count).map(|index| {
            let tint = [vec3(1.6, 0.7, 0.3), vec3(0.3, 0.9, 1.6), vec3(0.7, 1.4, 0.5)][index % 3];
            Lamp {
                position: spot() + Vec3::Y * 2.7,
                radius: 30.0,
                color: tint * share,
                ..Lamp::default()
            }
        }));
        stage.load(&desc)?;
        let mut timing = Timing::default();
        for frame in 0..120 {
            stage.draw((frame >= 40).then_some(&mut timing))?;
        }
        println!("{count} lamps that all reach each other");
        timing.report(&["lighting", "fog", "compose"]);
        spent.push(timing.passes.iter().map(|(_, sum)| sum).sum::<f32>() / timing.frames as f32);
        let quick = stage.picture(&format!("crowded-{count}"))?;
        if count > 300 {
            continue;
        }
        let exact = traced(stage, &format!("crowded-{count}"))?;
        let (light, apart) = (mean(&quick) / mean(&exact), gap(&quick, &exact));
        println!("brightness {light:.3} of the path tracer, mean difference {apart:.2}");
        if !(0.93..1.07).contains(&light) {
            return Err(Error::new("lamps.crowded", "drawn lamps give another brightness"));
        }
    }
    println!("3000 lamps cost {:.2} times as much as 30", spent[2] / spent[0]);
    Ok(())
}

fn main() -> Result<()> {
    let mut stage = Stage::new("lamps")?;
    stage.eye = vec3(0.0, 2.0, 7.0);
    stage.target = vec3(0.0, 1.6, 0.0);
    let asked = |name: &str| std::env::args().any(|argument| argument == name);
    if asked("--crowded") {
        crowded(&mut stage)?;
        return stage.finish();
    }
    if !asked("--many") {
        pictures(&mut stage)?;
    }
    many(&mut stage)?;
    crowded(&mut stage)?;
    stage.finish()
}
