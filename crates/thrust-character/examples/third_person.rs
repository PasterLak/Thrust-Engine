use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use thrust_asset::{AssetStore, Mesh, save_png};
use thrust_character::{Around, Character, Contact, Ground, Input, Mannequin, Settings};
use thrust_core::math::{Affine3A, Vec3, vec2, vec3};
use thrust_core::{Error, Result};
use thrust_gl::{
    Environment, Instance, InstanceId, Material, MaterialId, MeshId, Motion, Quality, Renderer,
    RendererConfig, SceneDesc, SceneHost, SceneMesh, View, Visibility,
};
use thrust_physics::RigidBodies;
use thrust_platform::{GlConfig, GlContext, GlFlavor};

const SIZE: [u32; 2] = [960, 720];
const DELTA: f32 = 1.0 / 60.0;
const FALL: usize = 470;
const RISE: usize = 610;
const END: usize = 720;
const BLOCKS: [(Vec3, Vec3); 7] = [
    (vec3(0.0, 0.08, 4.0), vec3(1.5, 0.08, 0.2)),
    (vec3(0.0, 0.16, 4.4), vec3(1.5, 0.16, 0.2)),
    (vec3(0.0, 0.24, 4.8), vec3(1.5, 0.24, 0.2)),
    (vec3(0.0, 0.32, 6.2), vec3(1.5, 0.32, 1.2)),
    (vec3(-4.0, 0.9, 3.0), vec3(0.4, 0.9, 3.0)),
    (vec3(3.5, 0.5, 8.0), vec3(0.8, 0.5, 0.8)),
    (vec3(2.4, 0.25, 2.0), vec3(0.5, 0.25, 0.5)),
];

fn block(half: Vec3, material: usize) -> SceneMesh {
    let mut mesh = Mesh::default();
    for axis in 0..3 {
        for side in [-1.0, 1.0] {
            let mut normal = Vec3::ZERO;
            normal[axis] = side;
            let across = vec3(normal.y, normal.z, normal.x);
            let along = normal.cross(across);
            let corner = |a: f32, b: f32| ((normal + across * a + along * b) * half).to_array();
            let corners = [
                corner(-1.0, -1.0),
                corner(1.0, -1.0),
                corner(1.0, 1.0),
                corner(-1.0, 1.0),
            ];
            let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
            mesh.quad(corners, uvs, normal.to_array());
        }
    }
    SceneMesh {
        parts: vec![(MaterialId(material), mesh)],
        flexible: false,
    }
}

fn height(place: Vec3) -> f32 {
    let on = |(center, half): &&(Vec3, Vec3)| {
        let out = (place - *center).abs() - *half;
        out.x < 0.0 && out.z < 0.0 && center.y + half.y < place.y + 0.45
    };
    let tops = BLOCKS.iter().filter(on).map(|(center, half)| center.y + half.y);
    tops.fold(0.0, f32::max)
}

fn scene(mannequin: &Mannequin) -> (SceneDesc, usize) {
    let still = |mesh, transform| Instance {
        mesh,
        transform,
        visibility: Visibility::Solid,
        motion: Motion::Still,
    };
    let plain = |color| Material {
        color,
        roughness: 0.85,
        ..Material::default()
    };
    let mut materials = Mannequin::materials().to_vec();
    materials.extend([plain([0.32, 0.35, 0.38]), plain([0.75, 0.38, 0.1])]);
    let mut meshes = vec![mannequin.scene_mesh([0, 1]), block(vec3(40.0, 0.5, 40.0), 2)];
    let mut instances = vec![still(MeshId(1), Affine3A::from_translation(Vec3::Y * -0.5))];
    for (center, half) in BLOCKS {
        instances.push(still(MeshId(meshes.len()), Affine3A::from_translation(center)));
        meshes.push(block(half, 3));
    }
    instances.push(Instance {
        motion: Motion::Guided,
        ..still(MeshId(0), Affine3A::IDENTITY)
    });
    let person = instances.len() - 1;
    let desc = SceneDesc {
        materials,
        meshes,
        instances,
        skins: vec![mannequin.skin(0)],
        ..SceneDesc::default()
    };
    (desc, person)
}

fn wanted(frame: usize) -> Input {
    let ahead = |run| Input {
        walk: vec2(0.0, 1.0),
        run,
        ..Input::default()
    };
    match frame {
        60..200 => ahead(false),
        200..290 => Input {
            look: vec2(-0.02, 0.0),
            ..ahead(true)
        },
        290..400 => Input {
            jump: frame == 330,
            ..ahead(true)
        },
        400..FALL => ahead(false),
        690..END => Input {
            look: vec2(0.02, 0.0),
            ..Input::default()
        },
        _ => Input::default(),
    }
}

fn main() -> Result<()> {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.cache/third-person");
    std::fs::create_dir_all(&folder).map_err(Error::wrap("example.cache", folder.display()))?;
    let context = GlContext::offscreen(GlConfig {
        flavor: GlFlavor::Desktop,
        debug: true,
        vertical_sync: false,
    })?;
    let config = RendererConfig {
        output: SIZE,
        quality: Quality::default(),
        coding: None,
    };
    let mut renderer = Renderer::new(context, &config)?;
    let start = Instant::now();
    let mannequin = Mannequin::new();
    println!(
        "mannequin of {} triangles built in {:.0} ms",
        (mannequin.shell.0.indices.len() + mannequin.joints.0.indices.len()) / 3,
        start.elapsed().as_secs_f32() * 1000.0
    );
    let (desc, person) = scene(&mannequin);
    renderer.load_scene(&desc, &Arc::new(AssetStore::folder(&folder, &folder)))?;
    let mut character = Character::new(&mannequin, Settings::default())?;
    let mut bodies = RigidBodies::new(0.2, 1.7);
    bodies.add_wall(vec3(0.0, -0.5, 0.0), vec3(40.0, 0.5, 40.0), 0.0);
    for (center, half) in BLOCKS {
        bodies.add_wall(center, half, 0.0);
    }
    let mut ragdoll = bodies.add_ragdoll(&mannequin.bones());
    let mut places = character.places()[0].to_vec();
    let mut contact = Contact {
        grounded: true,
        ..Contact::default()
    };
    let environment = Environment {
        hour: 10.0,
        wind: 0.0,
        ..Environment::default()
    };
    let (mut spent, mut heard) = (0.0, 0);
    for frame in 0..END {
        let input = wanted(frame);
        let mut around = Around {
            ground: &mut |place| {
                Some(Ground {
                    height: height(place),
                    normal: Vec3::Y,
                })
            },
            free_way: &mut |_, _| 1.0,
        };
        if frame == FALL {
            let [now, before] = character.places();
            bodies.fall(&mut ragdoll, now, before, DELTA);
            let chest = now[2].1;
            bodies.kick(ragdoll.bodies()[2], chest, vec3(25.0, 10.0, 60.0));
            character.fall();
        }
        let outcome = if character.memory.down {
            let limp = (1.0 - (frame - FALL) as f32 / 40.0).max(0.0);
            bodies.flex(&ragdoll, character.turns(), limp * 200.0);
            bodies.advance(DELTA, None, |_, _| {});
            for (place, body) in places.iter_mut().zip(ragdoll.bodies()) {
                let (_, turn, position) = bodies.shown(*body).to_scale_rotation_translation();
                *place = (turn, position);
            }
            let outcome = character.lie(&input, &places, DELTA, &mut around);
            if frame == RISE {
                let hips = places[0].1;
                contact.feet = vec3(hips.x, height(hips), hips.z);
                character.rise(contact.feet);
                bodies.stow(&mut ragdoll);
            }
            outcome
        } else {
            let start = Instant::now();
            let outcome = character.step(&input, &contact, DELTA, &mut around, |_| heard += 1);
            spent += start.elapsed().as_secs_f32() * 1e6;
            contact.velocity = outcome.velocity;
            contact.feet += outcome.velocity * DELTA;
            let floor = height(contact.feet);
            let near = if outcome.velocity.y <= 0.0 && contact.grounded {
                0.2
            } else {
                0.0
            };
            contact.grounded = contact.feet.y <= floor + near;
            if contact.grounded {
                contact.feet.y = floor;
            }
            outcome
        };
        renderer.guide(InstanceId(person), Some(character.place()));
        if let Some(actor) = renderer.actor(InstanceId(person)) {
            actor.bones.copy_from_slice(character.matrices());
        }
        let mut view = View {
            eye: outcome.eye,
            forward: outcome.forward,
            vertical_fov: 1.0,
            time: frame as f32 * DELTA,
            delta: DELTA,
            reset: frame == 0,
            debug: 0,
        };
        let shots = [30, 150, 190, 260, 345, 362, 377, 490, 540, 630, 652, 675];
        if !shots.contains(&frame) {
            continue;
        }
        let near = character.joint(0).translation;
        let front = character.place().transform_vector3(vec3(-1.4, 0.35, 1.9));
        for (name, eye) in [("game", view.eye), ("front", Vec3::from(near) + front)] {
            if name == "front" {
                (view.eye, view.forward) = (eye, (Vec3::from(near) - eye).normalize());
            }
            (0..3).try_for_each(|_| renderer.render(&view, &environment))?;
            let pixels = renderer.read_picture()?;
            save_png(&folder.join(format!("{name}-{frame:03}.png")), SIZE, &pixels)?;
        }
    }
    println!(
        "a step takes {:.1} microseconds, {heard} footsteps",
        spent / END as f32
    );
    let problems = renderer.problems()?;
    println!("errors and debug messages: {problems}");
    if problems > 0 || heard < 10 {
        return Err(Error::new("example.problems", "the picture or the walk is wrong"));
    }
    Ok(())
}
