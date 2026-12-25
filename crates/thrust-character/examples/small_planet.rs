use std::path::PathBuf;
use thrust_asset::{AssetStore, Mesh, Vertex, encode_normal, save_png};
use thrust_character::{Around, Character, Contact, Ground, Input, Mannequin, Settings, WALK};
use thrust_core::math::{Affine3A, Quat, Vec3, vec2, vec3};
use thrust_core::{Error, Result};
use thrust_gl::{
    Environment, Globe, Instance, Material, Motion, Quality, Renderer, RendererConfig, SceneDesc, SceneMesh,
    Space, View, Visibility,
};
use thrust_platform::{GlConfig, GlContext, GlFlavor};

const SIZE: [u32; 2] = [960, 720];
const DELTA: f32 = 1.0 / 60.0;
const RADIUS: f32 = 9.0;
const RINGS: usize = 96;
const PICTURES: usize = 8;

fn height(up: Vec3) -> f32 {
    let wave = (up.x * 5.0).sin() * (up.y * 4.0 + 1.0).sin() + (up.z * 6.0 + up.x * 2.0).sin() * 0.6;
    RADIUS + wave * 0.22
}

fn normal(up: Vec3) -> Vec3 {
    let side = up.any_orthonormal_vector();
    let other = up.cross(side);
    let point = |way: Vec3| {
        let up = (up + way * 0.01).normalize();
        up * height(up)
    };
    let along = point(side) - point(-side);
    let across = point(other) - point(-other);
    along.cross(across).normalize()
}

fn planet() -> Mesh {
    let mut mesh = Mesh::default();
    let columns = RINGS * 2;
    for ring in 0..=RINGS {
        for column in 0..=columns {
            let (v, u) = (ring as f32 / RINGS as f32, column as f32 / columns as f32);
            let turn = Quat::from_rotation_y(u * std::f32::consts::TAU);
            let up = turn * Quat::from_rotation_z(v * std::f32::consts::PI) * Vec3::Y;
            mesh.vertices.push(Vertex {
                position: (up * height(up)).to_array(),
                normal: encode_normal(normal(up).to_array()),
                uv: [u, v],
            });
        }
    }
    for corner in (0..RINGS).flat_map(|ring| (0..columns).map(move |column| ring * (columns + 1) + column)) {
        let [here, below] = [corner, corner + columns + 1].map(|index| index as u32);
        mesh.indices
            .extend([here, below, here + 1, here + 1, below, below + 1]);
    }
    mesh
}

fn post() -> Mesh {
    let mut mesh = Mesh::default();
    for side in 0..4 {
        let turn = Quat::from_rotation_y(side as f32 * std::f32::consts::FRAC_PI_2);
        let corner = |x: f32, y: f32| (turn * vec3(x * 0.12, y, 0.12)).to_array();
        let corners = [
            corner(-1.0, 0.0),
            corner(1.0, 0.0),
            corner(1.0, 1.4),
            corner(-1.0, 1.4),
        ];
        mesh.quad(corners, [[0.0; 2]; 4], (turn * Vec3::Z).to_array());
    }
    mesh
}

fn scene(mannequin: &Mannequin) -> SceneDesc {
    let plain = |color| Material {
        color,
        roughness: 0.9,
        ..Material::default()
    };
    let part = |material, mesh| SceneMesh {
        parts: vec![(material, mesh)],
        flexible: false,
    };
    let placed = |mesh, transform, motion| Instance {
        mesh,
        transform,
        visibility: Visibility::Solid,
        motion,
    };
    let mut materials = Mannequin::materials().to_vec();
    materials.extend([plain([0.16, 0.24, 0.1]), plain([0.75, 0.38, 0.1])]);
    let mut instances = vec![
        placed(0, Affine3A::IDENTITY, Motion::Guided),
        placed(1, Affine3A::IDENTITY, Motion::Still),
    ];
    instances.extend((0..60).map(|index| {
        let share = (index as f32 + 0.5) / 60.0;
        let turn = Quat::from_rotation_y(index as f32 * 2.4);
        let up = turn * Quat::from_rotation_z((1.0 - 2.0 * share).acos()) * Vec3::Y;
        let stands = Quat::from_rotation_arc(Vec3::Y, up);
        let place = Affine3A::from_rotation_translation(stands, up * (height(up) - 0.05));
        placed(2, place, Motion::Still)
    }));
    SceneDesc {
        meshes: vec![mannequin.scene_mesh([0, 1]), part(2, planet()), part(3, post())],
        materials,
        instances,
        skins: vec![mannequin.skin(0)],
        ..SceneDesc::default()
    }
}

fn main() -> Result<()> {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.cache/small-planet");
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
    let mannequin = Mannequin::new();
    renderer.load_scene(&scene(&mannequin), &AssetStore::folder(&folder, &folder))?;
    let sun = Globe {
        place: thrust_core::world::Place::default() + thrust_core::math::DVec3::new(9.0e10, 7.0e10, 9.0e10),
        radius: 6.96e8,
        glow: Vec3::splat(40.0),
        ..Globe::default()
    };
    renderer.set_space(Some(&Space {
        globes: vec![sun],
        star: 0,
        air: 0.0,
    }))?;
    let mut character = Character::new(&mannequin, Settings::default())?;
    let mut contact = Contact {
        feet: Vec3::Y * height(Vec3::Y),
        grounded: true,
        ..Contact::default()
    };
    let frames = (RADIUS * std::f32::consts::TAU / WALK.speed / DELTA) as usize;
    let (mut steps, mut lowest, mut jumps) = (0, RADIUS, 0);
    for frame in 0..frames {
        character.stand_along(contact.feet);
        let up = character.up();
        let input = Input {
            walk: vec2(0.0, 1.0),
            jump: frame % 240 == 200,
            ..Input::default()
        };
        let mut around = Around {
            ground: &mut |place: Vec3| {
                let below = place.normalize();
                Some(Ground {
                    height: (below * height(below)).dot(up),
                    normal: normal(below),
                })
            },
            free_way: &mut |_, to: Vec3| {
                if to.length() > height(to.normalize()) + 0.2 {
                    1.0
                } else {
                    0.4
                }
            },
        };
        let outcome = character.step(&input, &contact, DELTA, &mut around, |_| steps += 1);
        jumps += u32::from(outcome.jumped);
        contact.velocity = outcome.velocity;
        let next = contact.feet + outcome.velocity * DELTA;
        let above = next.normalize();
        let floor = height(above);
        let near = if contact.grounded && !outcome.jumped {
            0.2
        } else {
            0.0
        };
        contact.grounded = next.length() <= floor + near && !outcome.jumped;
        contact.feet = above
            * if contact.grounded {
                floor
            } else {
                next.length().max(floor)
            };
        lowest = lowest.min(contact.feet.y);
        renderer.guide(0, Some(character.place()));
        if let Some(actor) = renderer.actor(0) {
            actor.bones.copy_from_slice(character.matrices());
        }
        if frame % (frames / PICTURES) != 60 {
            continue;
        }
        renderer.roll(outcome.roll);
        let view = View {
            eye: outcome.eye,
            forward: outcome.forward,
            vertical_fov: 1.0,
            time: frame as f32 * DELTA,
            delta: DELTA,
            reset: false,
            debug: 0,
        };
        (0..3).try_for_each(|_| renderer.render(&view, &Environment::default()))?;
        let pixels = renderer.read_picture()?;
        save_png(
            &folder.join(format!("{:02}.png", frame / (frames / PICTURES))),
            SIZE,
            &pixels,
        )?;
    }
    let problems = renderer.problems()?;
    println!("{steps} footsteps, {jumps} jumps, lowest point {lowest:.2}, errors {problems}");
    if problems > 0 || lowest > -RADIUS * 0.9 || jumps < 3 {
        return Err(Error::new(
            "example.planet",
            "the walk around the planet is wrong",
        ));
    }
    Ok(())
}
