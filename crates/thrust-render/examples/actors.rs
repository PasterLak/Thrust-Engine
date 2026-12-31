mod support;

use std::f32::consts::TAU;
use support::{Stage, Timing, changed, colored, difference, floor};
use thrust_animation::Pose;
use thrust_asset::{Bind, Influence, Joint, Local, Mesh, MorphDelta, Skeleton, Vertex, encode_normal};
use thrust_core::math::{Affine3A, Quat, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_render::{
    Instance, InstanceId, MaterialId, MeshId, Motion, SceneDesc, SceneMesh, Skin, SkinPart, Visibility,
};

const BONES: usize = 24;
const RINGS: usize = 96;
const SIDES: usize = 32;
const HEIGHT: f32 = 2.4;
const CROWD: usize = 100;

fn skeleton() -> Skeleton {
    let step = HEIGHT / BONES as f32;
    Skeleton {
        joints: (0..BONES)
            .map(|index| Joint {
                name: String::new(),
                parent: index.checked_sub(1),
                rest: Local {
                    position: Vec3::Y * if index == 0 { 0.0 } else { step },
                    ..Local::IDENTITY
                },
            })
            .collect(),
        binds: (0..BONES)
            .map(|joint| Bind {
                joint,
                inverse: Affine3A::from_translation(-Vec3::Y * step * joint as f32),
            })
            .collect(),
        morphs: vec![0.0],
    }
}

fn tentacle() -> (Mesh, SkinPart) {
    let mut mesh = Mesh::default();
    let mut part = SkinPart {
        morphs: vec![Vec::new()],
        ..SkinPart::default()
    };
    for ring in 0..=RINGS {
        let up = ring as f32 / RINGS as f32;
        let radius = 0.28 * (1.0 - up * 0.85);
        let along = (up * BONES as f32 - 0.5).max(0.0);
        let bone = (along as usize).min(BONES - 1);
        let next = (bone + 1).min(BONES - 1);
        let second = ((along - bone as f32).clamp(0.0, 1.0) * 65535.0) as u16;
        for side in 0..=SIDES {
            let angle = side as f32 / SIDES as f32 * TAU;
            let out = vec3(angle.cos(), 0.0, angle.sin());
            mesh.vertices.push(Vertex {
                position: (out * radius + Vec3::Y * up * HEIGHT).to_array(),
                normal: encode_normal(out.to_array()),
                uv: [angle, up],
            });
            part.influences.push(Influence {
                binds: [bone as u16, next as u16, 0, 0],
                weights: [u16::MAX - second, second, 0, 0],
            });
            let bulge = (-(up - 0.5).powi(2) * 60.0).exp() * 0.3;
            part.morphs[0].push(MorphDelta {
                position: (out * bulge).to_array(),
                normal: 511 | 511 << 10 | 511 << 20,
            });
        }
    }
    let row = SIDES as u32 + 1;
    for corner in (0..RINGS as u32).flat_map(|ring| (0..SIDES as u32).map(move |side| ring * row + side)) {
        mesh.indices.extend([
            corner,
            corner + row,
            corner + 1,
            corner + 1,
            corner + row,
            corner + row + 1,
        ]);
    }
    (mesh, part)
}

fn bend(pose: &mut Pose, time: f32, phase: f32) {
    for (index, joint) in pose.joints.iter_mut().enumerate().skip(1) {
        let wave = (time * 2.0 + phase + index as f32 * 0.35).sin() * 0.11;
        joint.rotation = Quat::from_rotation_z(wave) * Quat::from_rotation_x(wave * 0.6);
    }
    pose.morphs[0] = 0.5 + 0.5 * (time * 1.7 + phase).sin();
}

fn deform(mesh: &Mesh, part: &SkinPart, bones: &[Affine3A], weight: f32) -> Mesh {
    let mut output = mesh.clone();
    for (index, vertex) in output.vertices.iter_mut().enumerate() {
        let influence = part.influences[index];
        let rest = Vec3::from(vertex.position) + Vec3::from(part.morphs[0][index].position) * weight;
        let angle = vertex.uv[0];
        let normal = vec3(angle.cos(), 0.0, angle.sin());
        let (mut place, mut turned) = (Vec3::ZERO, Vec3::ZERO);
        for (bone, weight) in influence.binds.iter().zip(influence.weights) {
            let share = f32::from(weight) / 65535.0;
            place += bones[usize::from(*bone)].transform_point3(rest) * share;
            turned += bones[usize::from(*bone)].transform_vector3(normal) * share;
        }
        vertex.position = place.to_array();
        vertex.normal = encode_normal(turned.normalize().to_array());
    }
    output
}

fn scene(mesh: Mesh, skin: Option<SkinPart>, places: &[Vec3]) -> SceneDesc {
    let still = |mesh, transform| Instance {
        mesh,
        transform,
        visibility: Visibility::Solid,
        motion: Motion::Still,
    };
    let mut instances = vec![still(MeshId(0), Affine3A::IDENTITY)];
    instances.extend(
        places
            .iter()
            .map(|place| still(MeshId(1), Affine3A::from_translation(*place))),
    );
    SceneDesc {
        materials: vec![colored([0.4; 3], 0.9), colored([0.7, 0.25, 0.15], 0.5)],
        meshes: vec![
            floor(0, 40.0),
            SceneMesh {
                parts: vec![(MaterialId(1), mesh)],
                flexible: false,
            },
        ],
        instances,
        skins: skin
            .into_iter()
            .map(|part| Skin {
                mesh: MeshId(1),
                bones: BONES,
                morphs: 1,
                parts: vec![part],
            })
            .collect(),
        ..SceneDesc::default()
    }
}

fn animate(stage: &mut Stage, skeleton: &Skeleton, pose: &mut Pose, instance: usize, time: f32) {
    bend(pose, time, instance as f32 * 1.3);
    if let Some(actor) = stage.renderer.actor(InstanceId(instance)) {
        pose.matrices(skeleton, actor.bones);
        actor.morphs.copy_from_slice(&pose.morphs);
    }
}

fn main() -> Result<()> {
    let mut stage = Stage::new("actors")?;
    let skeleton = skeleton();
    let (mesh, part) = tentacle();
    let mut pose = Pose::rest(&skeleton);
    stage.eye = vec3(0.0, 2.0, 5.0);
    stage.target = vec3(0.0, 1.2, 0.0);

    let mut bones = [Affine3A::IDENTITY; BONES];
    bend(&mut pose, 0.4, 1.3);
    pose.matrices(&skeleton, &mut bones);
    let fixed = deform(&mesh, &part, &bones, pose.morphs[0]);
    let mut pictures = Vec::new();
    let cases = [
        ("cpu", scene(fixed, None, &[Vec3::ZERO])),
        ("gpu", scene(mesh.clone(), Some(part.clone()), &[Vec3::ZERO])),
        ("rest", scene(mesh.clone(), None, &[Vec3::ZERO])),
    ];
    for (name, desc) in &cases {
        stage.load(desc)?;
        animate(&mut stage, &skeleton, &mut pose, 1, 0.4);
        for _ in 0..60 {
            stage.draw(None)?;
        }
        pictures.push(stage.picture(name)?);
    }
    let area = changed(&pictures[0], &pictures[2], 24);
    let same = difference(&pictures[0], &pictures[1], &area);
    let other = difference(&pictures[0], &pictures[2], &area);
    println!("mean difference where the pose shows: GPU to CPU {same:.3}, to the rest pose {other:.3}");
    if same > 1.0 || other < 20.0 {
        return Err(Error::new(
            "actors.pose",
            "the GPU pose differs from the CPU pose",
        ));
    }

    let side = CROWD.isqrt();
    let places: Vec<_> = (0..CROWD)
        .map(|index| {
            vec3(
                (index % side) as f32 * 1.4 - 6.3,
                0.0,
                (index / side) as f32 * -1.4,
            )
        })
        .collect();
    stage.eye = vec3(0.0, 5.0, 9.0);
    stage.target = vec3(0.0, 0.5, -4.0);
    stage.load(&scene(mesh, Some(part), &places))?;
    for (label, moving) in [("moving", true), ("resting", false)] {
        let mut timing = Timing::default();
        for frame in 0..160 {
            let time = stage.time();
            if moving {
                for instance in 1..=CROWD {
                    animate(&mut stage, &skeleton, &mut pose, instance, time);
                }
            }
            stage.draw((frame >= 40).then_some(&mut timing))?;
        }
        println!("{CROWD} actors, {} triangles each, {label}", RINGS * SIDES * 2);
        timing.report(&["skin", "skin_refit", "skin_rebuild", "tlas", "gbuffer"]);
        if moving {
            stage.picture("crowd")?;
        }
    }
    stage.finish()
}
