mod support;

use support::{Stage, Timing, colored, floor};
use thrust_asset::{Mesh, Vertex, encode_normal, save_png};
use thrust_core::math::{Affine3A, Quat, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_render::{
    Decal, DecalId, Instance, Material, MaterialFlags, MaterialId, MeshId, Motion, SceneDesc, SceneMesh,
    SceneRoom, Visibility,
};

const SIDE: u32 = 256;
const SAMPLES: usize = 160;

fn sphere(material: usize) -> SceneMesh {
    let (rows, columns) = (48u32, 96u32);
    let mut mesh = Mesh::default();
    for row in 0..=rows {
        for column in 0..=columns {
            let down = row as f32 / rows as f32 * std::f32::consts::PI;
            let turn = column as f32 / columns as f32 * std::f32::consts::TAU;
            let normal = vec3(down.sin() * turn.cos(), down.cos(), down.sin() * turn.sin());
            mesh.vertices.push(Vertex {
                position: normal.to_array(),
                normal: encode_normal(normal.to_array()),
                uv: [column as f32 / columns as f32, row as f32 / rows as f32],
            });
        }
    }
    for row in 0..rows {
        for column in 0..columns {
            let a = row * (columns + 1) + column;
            let b = a + columns + 1;
            mesh.indices.extend([a, a + 1, b, b, a + 1, b + 1]);
        }
    }
    SceneMesh {
        parts: vec![(MaterialId(material), mesh)],
        flexible: false,
    }
}

fn block(material: usize) -> SceneMesh {
    let mut mesh = Mesh::default();
    for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
        for side in [-1.0, 1.0] {
            let normal = axis * side;
            let u = vec3(axis.y, axis.z, axis.x);
            let v = normal.cross(u);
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
    SceneMesh {
        parts: vec![(MaterialId(material), mesh)],
        flexible: false,
    }
}

fn clear(color: [f32; 3], roughness: f32, ior: f32) -> Material {
    Material {
        ior,
        flags: MaterialFlags::GLASS,
        ..colored(color, roughness)
    }
}

fn paint(stage: &Stage, name: &str, pixel: impl Fn(f32, f32) -> [u8; 4]) -> Result<()> {
    let place = |index: u32| (index as f32 + 0.5) / SIDE as f32 * 2.0 - 1.0;
    let pixels: Vec<u8> = (0..SIDE * SIDE)
        .flat_map(|index| pixel(place(index % SIDE), place(index / SIDE)))
        .collect();
    save_png(&stage.folder.join(name), [SIDE; 2], &pixels)
}

fn instance(mesh: usize, scale: Vec3, turn: Quat, position: Vec3, glass: bool) -> Instance {
    Instance {
        mesh: MeshId(mesh),
        transform: Affine3A::from_scale_rotation_translation(scale, turn, position),
        visibility: if glass {
            Visibility::Shadowless
        } else {
            Visibility::Solid
        },
        motion: Motion::Still,
    }
}

fn down(position: Vec3, size: f32) -> Affine3A {
    Affine3A::from_scale_rotation_translation(
        vec3(size, size, 0.4),
        Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2),
        position,
    )
}

fn scene(glass: bool, marked: bool) -> SceneDesc {
    let upright = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    let mut desc = SceneDesc {
        materials: vec![
            Material {
                albedo: Some("checker.png".into()),
                uv_scale: 8.0,
                ..colored([0.8; 3], 0.9)
            },
            colored([0.75, 0.2, 0.12], 0.9),
            colored([0.15, 0.3, 0.7], 0.9),
            clear([0.97, 0.99, 0.98], 0.0, 1.5),
            clear([0.25, 0.8, 0.45], 0.0, 1.5),
            clear([0.95; 3], 0.0, 1.0),
            clear([0.95; 3], 0.35, 1.0),
            Material {
                albedo: Some("mark.png".into()),
                cutout: true,
                ..colored([1.0; 3], 0.5)
            },
            Material {
                metal: 1.0,
                ..colored([0.9; 3], 0.04)
            },
        ],
        meshes: vec![
            floor(0, 12.0),
            block(1),
            block(2),
            sphere(3),
            block(4),
            floor(5, 0.7),
            floor(6, 0.7),
            block(8),
        ],
        instances: vec![
            instance(0, Vec3::ONE, Quat::IDENTITY, Vec3::ZERO, false),
            instance(
                1,
                vec3(0.7, 1.6, 0.7),
                Quat::from_rotation_y(0.4),
                vec3(-2.0, 0.8, -2.0),
                false,
            ),
            instance(
                2,
                vec3(0.7, 1.2, 0.7),
                Quat::from_rotation_y(0.2),
                vec3(0.4, 0.6, -2.4),
                false,
            ),
            instance(
                1,
                vec3(0.6, 1.2, 0.6),
                Quat::IDENTITY,
                vec3(2.9, 0.6, -2.0),
                false,
            ),
            instance(
                7,
                vec3(5.0, 3.0, 0.1),
                Quat::from_rotation_y(-0.25),
                vec3(1.5, 1.5, -5.0),
                false,
            ),
        ],
        room: SceneRoom {
            decals: 2,
            ..SceneRoom::default()
        },
        ..SceneDesc::default()
    };
    if glass {
        desc.instances.extend([
            instance(3, Vec3::splat(0.75), Quat::IDENTITY, vec3(-1.9, 0.85, 0.5), true),
            instance(
                4,
                vec3(0.7, 1.3, 0.7),
                Quat::from_rotation_y(0.6),
                vec3(-0.1, 0.66, 0.4),
                true,
            ),
            instance(5, Vec3::ONE, upright, vec3(1.4, 0.75, 0.3), true),
            instance(6, Vec3::ONE, upright, vec3(2.95, 0.75, 0.3), true),
        ]);
    }
    if marked {
        desc.decals.extend([
            Decal {
                transform: down(vec3(0.0, 0.0, 2.6), 1.2),
                material: MaterialId(7),
                opacity: 1.0,
            },
            Decal {
                transform: down(vec3(0.9, 0.0, -3.6), 1.4),
                material: MaterialId(7),
                opacity: 1.0,
            },
        ]);
    }
    desc
}

fn settle(stage: &mut Stage, frames: usize) -> Result<()> {
    (0..frames).try_for_each(|_| stage.draw(None))
}

fn band(pixels: &[u8]) -> &[u8] {
    &pixels[pixels.len() / 5 * 2 / 4 * 4..]
}

fn gap(a: &[u8], b: &[u8]) -> f32 {
    let (a, b) = (band(a), band(b));
    support::difference(a, b, &vec![true; a.len() / 4])
}

fn share(a: &[u8], b: &[u8]) -> f32 {
    let area = support::changed(band(a), band(b), 16);
    area.iter().filter(|changed| **changed).count() as f32 / area.len() as f32
}

fn against_paths(stage: &mut Stage, name: &str, desc: &SceneDesc) -> Result<(Vec<u8>, f32)> {
    stage.load(desc)?;
    settle(stage, 80)?;
    let quick = stage.picture(name)?;
    stage.renderer.trace_paths(true);
    settle(stage, SAMPLES)?;
    let exact = stage.picture(&format!("{name}-paths"))?;
    stage.renderer.trace_paths(false);
    let apart = gap(&quick, &exact);
    println!("{name}: mean difference to the path tracer {apart:.2}");
    Ok((quick, apart))
}

fn main() -> Result<()> {
    let mut stage = Stage::new("glass")?;
    stage.eye = vec3(0.4, 1.7, 5.4);
    stage.target = vec3(0.4, 0.6, 0.0);
    paint(&stage, "checker.png", |x, y| {
        let light = (x > 0.0) == (y > 0.0);
        let tone = if light { 220 } else { 90 };
        [tone, tone, tone, 255]
    })?;
    paint(&stage, "mark.png", |x, y| {
        let far = x.hypot(y);
        let ring = (far * 9.0).sin() > 0.0 || y.abs() < 0.08;
        let color = if ring { [230, 60, 20] } else { [250, 220, 60] };
        [color[0], color[1], color[2], 255]
    })?;
    paint(&stage, "mark.alpha.png", |x, y| {
        let cover = (((0.95 - x.hypot(y)) * 20.0).clamp(0.0, 1.0) * 255.0) as u8;
        [cover, cover, cover, 255]
    })?;
    let (_, plain) = against_paths(&mut stage, "plain", &scene(false, false))?;
    let (_, apart) = against_paths(&mut stage, "glass", &scene(true, false))?;
    if apart > plain + 4.0 {
        return Err(Error::new(
            "glass.reference",
            "glass differs from the path tracer",
        ));
    }
    let (marked, painted) = against_paths(&mut stage, "decals", &scene(false, true))?;
    if painted > plain + 2.0 {
        return Err(Error::new("glass.decals", "decals differ from the path tracer"));
    }
    for id in 0..2 {
        stage.renderer.set_decal(DecalId(id), 0.0)?;
    }
    settle(&mut stage, 60)?;
    let cleared = stage.picture("decals-off")?;
    let added = stage.renderer.add_decal(&Decal {
        transform: down(vec3(0.0, 0.0, 2.6), 1.2),
        material: MaterialId(7),
        opacity: 1.0,
    })?;
    settle(&mut stage, 60)?;
    let again = stage.picture("decals-added")?;
    println!(
        "decals cover {:.1} % of the picture, one added later {:.1} %",
        share(&marked, &cleared) * 100.0,
        share(&again, &cleared) * 100.0
    );
    if share(&marked, &cleared) < 0.02 || share(&again, &cleared) < 0.01 {
        return Err(Error::new("glass.marks", "a decal is not visible"));
    }
    stage.renderer.remove_decal(added)?;
    if stage.renderer.remove_decal(added).is_ok() {
        return Err(Error::new("glass.id", "a removed decal was removed again"));
    }
    for (name, desc) in [
        ("nothing", scene(false, false)),
        ("glass", scene(true, false)),
        ("1000 decals", crowded()),
    ] {
        stage.load(&desc)?;
        let mut timing = Timing::default();
        for frame in 0..160 {
            stage.draw((frame >= 60).then_some(&mut timing))?;
        }
        println!("{name}");
        timing.report(&["gbuffer", "lighting", "compose", "glass"]);
        stage.picture(&format!("time-{}", name.replace(' ', "-")))?;
    }
    stage.finish()
}

fn crowded() -> SceneDesc {
    let mut desc = scene(false, false);
    desc.decals = (0..1000)
        .map(|index| Decal {
            transform: down(
                vec3(
                    (index % 40) as f32 * 0.5 - 10.0,
                    0.0,
                    (index / 40) as f32 * 0.6 - 9.0,
                ),
                0.45,
            ),
            material: MaterialId(7),
            opacity: 1.0,
        })
        .collect();
    desc
}
