use std::f32::consts::{PI, TAU};
use thrust_animation::{Goal, Limb, Pose, joint_named};
use thrust_asset::{
    Bind, Channel, Clip, Influence, Interpolation, Joint, Local, Mesh, Skeleton, Track, Vertex, encode_normal,
};
use thrust_core::math::{Affine3A, Quat, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_physics::Bone;
use thrust_render::SkinPart;

const SIDES: usize = 20;
const CAPS: usize = 6;
const KEYS: usize = 32;

pub struct Part {
    pub name: &'static str,
    parent: &'static str,
    start: Vec3,
    end: Vec3,
    pub radius: f32,
    mass: f32,
    bend: f32,
    pub material: usize,
}

pub fn parts() -> Vec<Part> {
    let mut parts = Vec::new();
    let mut add = |name, parent, start, end, radius, mass, bend, material| {
        parts.push(Part {
            name,
            parent,
            start,
            end,
            radius,
            mass,
            bend,
            material,
        });
    };
    let up = |height: f32| vec3(0.0, height, 0.0);
    add("hips", "", up(0.95), up(1.05), 0.125, 14.0, 0.0, 1);
    add("spine", "hips", up(1.08), up(1.25), 0.12, 12.0, 0.4, 0);
    add("chest", "spine", up(1.25), up(1.4), 0.135, 14.0, 0.3, 0);
    add("neck", "chest", up(1.48), up(1.55), 0.05, 1.5, 0.4, 2);
    add("head", "neck", up(1.58), up(1.7), 0.1, 4.5, 0.4, 2);
    let sides = [
        (-0.1, ["thigh_r", "shin_r", "foot_r", "arm_r", "fore_r", "hand_r"]),
        (0.1, ["thigh_l", "shin_l", "foot_l", "arm_l", "fore_l", "hand_l"]),
    ];
    for (x, names) in sides {
        let ankle = vec3(x, 0.09, 0.0);
        add(
            names[0],
            "hips",
            vec3(x, 0.92, 0.0),
            vec3(x, 0.5, 0.0),
            0.075,
            9.0,
            0.9,
            1,
        );
        add(names[1], names[0], vec3(x, 0.5, 0.0), ankle, 0.052, 4.5, 0.9, 1);
        add(names[2], names[1], ankle, vec3(x, 0.05, 0.14), 0.045, 1.2, 0.4, 3);
        let out = x.signum();
        let along = |far: f32| vec3(out * (0.2 + far * 0.3), 1.42 - far * 0.95, 0.0);
        add(names[3], "chest", along(0.0), along(0.29), 0.048, 2.4, 1.2, 0);
        add(names[4], names[3], along(0.29), along(0.55), 0.038, 1.6, 1.0, 2);
        add(names[5], names[4], along(0.57), along(0.66), 0.036, 0.5, 0.4, 2);
    }
    let tail = |link: usize| vec3(0.0, 1.72 - link as f32 * 0.03, -0.1 - link as f32 * 0.075);
    let names = ["head", "tail_0", "tail_1", "tail_2", "tail_3", "tail_4"];
    for link in 0..5 {
        let radius = 0.034 - link as f32 * 0.004;
        add(
            names[link + 1],
            names[link],
            tail(link),
            tail(link + 1),
            radius,
            0.0,
            0.0,
            4,
        );
    }
    parts
}

pub fn skeleton(parts: &[Part]) -> Skeleton {
    let find = |name: &str| parts.iter().position(|part| part.name == name);
    let joints = parts.iter().map(|part| {
        let parent = find(part.parent);
        Joint {
            name: part.name.to_owned(),
            parent,
            rest: Local {
                position: part.start - parent.map_or(Vec3::ZERO, |parent| parts[parent].start),
                ..Local::IDENTITY
            },
        }
    });
    let binds = parts.iter().enumerate().map(|(joint, part)| Bind {
        joint,
        inverse: Affine3A::from_translation(-part.start),
    });
    Skeleton {
        joints: joints.collect(),
        binds: binds.collect(),
        morphs: Vec::new(),
    }
}

fn capsule(part: &Part, bone: usize, mesh: &mut Mesh, skin: &mut SkinPart) {
    let axis = (part.end - part.start).normalize();
    let turn = Quat::from_rotation_arc(Vec3::Y, axis);
    let first = mesh.vertices.len() as u32;
    let rows = CAPS * 2 + 1;
    for row in 0..=rows {
        let upper = row > CAPS;
        let step = if upper { row - 1 } else { row };
        let angle = step as f32 / (CAPS * 2) as f32 * PI - PI * 0.5;
        let base = if upper { part.end } else { part.start };
        for side in 0..=SIDES {
            let around = side as f32 / SIDES as f32 * TAU;
            let normal = turn
                * vec3(
                    angle.cos() * around.cos(),
                    angle.sin(),
                    angle.cos() * -around.sin(),
                );
            mesh.vertices.push(Vertex {
                position: (base + normal * part.radius).to_array(),
                normal: encode_normal(normal.to_array()),
                uv: [side as f32 / SIDES as f32, row as f32 / rows as f32],
            });
            skin.influences.push(Influence {
                binds: [bone as u16, 0, 0, 0],
                weights: [u16::MAX, 0, 0, 0],
            });
        }
    }
    let wide = SIDES as u32 + 1;
    for row in 0..rows as u32 {
        for side in 0..SIDES as u32 {
            let corner = first + row * wide + side;
            mesh.indices.extend([
                corner,
                corner + 1,
                corner + wide,
                corner + 1,
                corner + wide + 1,
                corner + wide,
            ]);
        }
    }
}

pub fn meshes(parts: &[Part], materials: usize) -> Vec<(Mesh, SkinPart)> {
    (0..materials)
        .map(|material| {
            let (mut mesh, mut skin) = (Mesh::default(), SkinPart::default());
            for (bone, part) in parts.iter().enumerate() {
                if part.material == material {
                    capsule(part, bone, &mut mesh, &mut skin);
                }
            }
            (mesh, skin)
        })
        .collect()
}

pub fn joint(skeleton: &Skeleton, name: &str) -> Result<usize> {
    joint_named(skeleton, name).ok_or_else(|| Error::new("people.joint", name.to_owned()))
}

pub fn limb(skeleton: &Skeleton, name: &str, bend: Vec3) -> Result<Limb> {
    let end = joint(skeleton, name)?;
    Limb::new(skeleton, end, bend).ok_or_else(|| Error::new("people.limb", name.to_owned()))
}

pub fn legs(skeleton: &Skeleton) -> Result<[Limb; 2]> {
    Ok([
        limb(skeleton, "foot_r", Vec3::Z)?,
        limb(skeleton, "foot_l", Vec3::Z)?,
    ])
}

pub fn stride(skeleton: &Skeleton, speed: f32, duration: f32) -> Result<Clip> {
    let limbs = legs(skeleton)?;
    let chest = joint(skeleton, "chest")?;
    let arms = [joint(skeleton, "arm_r")?, joint(skeleton, "arm_l")?];
    let fores = [joint(skeleton, "fore_r")?, joint(skeleton, "fore_l")?];
    let mut keys = Vec::new();
    for key in 0..=KEYS {
        let share = key as f32 / KEYS as f32;
        let mut pose = Pose::rest(skeleton);
        let turn = share * TAU;
        pose.joints[0].position += vec3(0.0, (turn * 2.0).cos() * 0.015 - 0.05, 0.0);
        for (limb, start) in limbs.iter().zip([0.0, 0.5]) {
            let phase = (share + start).fract();
            let reach = speed * duration * 0.3;
            let (ahead, lift, tilt) = if phase < 0.6 {
                (reach * (1.0 - phase / 0.3), 0.0, 0.0)
            } else {
                let swing = (phase - 0.6) / 0.4;
                let ease = swing * swing * (3.0 - 2.0 * swing);
                let high = (swing * PI).sin();
                (reach * (ease * 2.0 - 1.0), high * 0.14, high * 0.5)
            };
            let side = skeleton.joints[limb.joints()[0]].rest.position.x;
            let goal = Goal {
                turn: Some(Quat::from_rotation_x(tilt)),
                ..Goal::at(vec3(side, 0.09 + lift, ahead))
            };
            pose.reach(skeleton, limb, &goal);
        }
        for (arm, side) in arms.into_iter().zip([-1.0, 1.0]) {
            let swing = turn.cos() * side * 0.18 * speed;
            pose.joints[arm].rotation = Quat::from_rotation_x(swing) * Quat::from_rotation_z(side * -0.12);
        }
        for fore in fores {
            pose.joints[fore].rotation = Quat::from_rotation_x(-0.45);
        }
        pose.joints[chest].rotation = Quat::from_rotation_y(turn.cos() * 0.1);
        pose.joints[0].position.z += speed * duration * share;
        keys.push(pose);
    }
    let times: Vec<_> = (0..=KEYS)
        .map(|key| key as f32 / KEYS as f32 * duration)
        .collect();
    let track = |joint, channel| Track {
        joint,
        times: times.clone(),
        interpolation: Interpolation::Linear,
        channel,
    };
    let mut tracks: Vec<_> = (0..skeleton.joints.len())
        .map(|joint| {
            let turns = keys.iter().map(|pose| pose.joints[joint].rotation).collect();
            track(joint, Channel::Rotation(turns))
        })
        .collect();
    let places = keys.iter().map(|pose| pose.joints[0].position).collect();
    tracks.push(track(0, Channel::Position(places)));
    Ok(Clip {
        name: "stride".to_owned(),
        duration,
        tracks,
    })
}

pub fn bones(parts: &[Part]) -> Vec<Bone> {
    let solid = || parts.iter().filter(|part| part.mass > 0.0);
    solid()
        .map(|part| Bone {
            parent: solid().position(|other| other.name == part.parent),
            place: (Quat::IDENTITY, part.start),
            end: part.end,
            radius: part.radius,
            mass: part.mass,
            swing: match part.name {
                "shin_r" | "shin_l" => [[-0.05, 2.2], [-0.05, 0.05]],
                "fore_r" | "fore_l" => [[-2.3, 0.05], [-0.1, 0.1]],
                _ => [[-part.bend, part.bend]; 2],
            },
            twist: 0.4,
            friction: 1.5,
        })
        .collect()
}
