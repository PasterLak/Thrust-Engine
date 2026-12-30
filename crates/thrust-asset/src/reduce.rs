use crate::rig::normalize;
use crate::simplify::compact_from;
#[cfg(target_family = "wasm")]
use crate::without_meshopt as meshopt;
use crate::{Bind, Influence, Joint, Mesh, RigPart, Skeleton, Vertex, decode_normal};
use thrust_core::math::{Affine3A, Vec3};

const NORMAL_WEIGHT: f32 = 0.02;

#[derive(Clone, Copy, Debug)]
pub struct Reduction {
    pub error: f32,
    pub least_limb: f32,
}

#[derive(Clone)]
pub struct Reduced {
    pub parts: Vec<RigPart>,
    pub skeleton: Skeleton,
    pub joints: Vec<usize>,
}

fn places(skeleton: &Skeleton) -> Vec<Affine3A> {
    let mut places: Vec<Affine3A> = Vec::with_capacity(skeleton.joints.len());
    for joint in &skeleton.joints {
        let above = joint.parent.map_or(Affine3A::IDENTITY, |parent| places[parent]);
        places.push(above * joint.rest.matrix());
    }
    places
}

fn limbs(parts: &[RigPart], skeleton: &Skeleton, places: &[Affine3A]) -> Vec<f32> {
    let mut reaches = vec![0.0f32; skeleton.joints.len()];
    for part in parts {
        for (vertex, influence) in part.mesh.vertices.iter().zip(&part.influences) {
            for (bind, weight) in influence.binds.iter().zip(influence.weights) {
                let bind = &skeleton.binds[usize::from(*bind)];
                if weight == 0 {
                    continue;
                }
                let place = places[bind.joint] * bind.inverse;
                let place = place.transform_point3(vertex.position.into());
                let mut joint = Some(bind.joint);
                while let Some(index) = joint {
                    let reach = place.distance(places[index].translation.into());
                    reaches[index] = reaches[index].max(reach);
                    joint = skeleton.joints[index].parent;
                }
            }
        }
    }
    reaches
}

fn kept_joints(skeleton: &Skeleton, reaches: &[f32], least: f32) -> Vec<bool> {
    let mut kept = vec![false; reaches.len()];
    for index in (0..reaches.len()).rev() {
        let parent = skeleton.joints[index].parent;
        kept[index] |= parent.is_none() || reaches[index] >= least;
        if let Some(parent) = parent.filter(|_| kept[index]) {
            kept[parent] = true;
        }
    }
    kept
}

fn thin(skeleton: &Skeleton, places: &[Affine3A], kept: &[bool]) -> (Skeleton, Vec<usize>, Vec<u16>) {
    let joints: Vec<usize> = (0..kept.len()).filter(|index| kept[*index]).collect();
    let place = |joint: usize| joints.binary_search(&joint).unwrap_or(0);
    let mut binds: Vec<Bind> = Vec::new();
    let mut moved = Vec::with_capacity(skeleton.binds.len());
    for bind in &skeleton.binds {
        let mut joint = bind.joint;
        while let Some(parent) = skeleton.joints[joint].parent.filter(|_| !kept[joint]) {
            joint = parent;
        }
        let inverse = if joint == bind.joint {
            bind.inverse
        } else {
            places[joint].inverse() * places[bind.joint] * bind.inverse
        };
        let joint = place(joint);
        let known = binds
            .iter()
            .position(|other| other.joint == joint && other.inverse.abs_diff_eq(inverse, 1e-5));
        moved.push(known.unwrap_or(binds.len()) as u16);
        if known.is_none() {
            binds.push(Bind { joint, inverse });
        }
    }
    let skeleton = Skeleton {
        joints: joints
            .iter()
            .map(|joint| Joint {
                parent: skeleton.joints[*joint].parent.map(place),
                ..skeleton.joints[*joint].clone()
            })
            .collect(),
        binds,
        morphs: skeleton.morphs.clone(),
    };
    (skeleton, joints, moved)
}

fn follow(influence: &Influence, moved: &[u16]) -> Influence {
    let mut binds = [0; 4];
    let mut weights = [0.0; 4];
    let mut used = 0;
    for (bind, weight) in influence.binds.iter().zip(influence.weights) {
        if weight == 0 {
            continue;
        }
        let bind = moved[usize::from(*bind)];
        let slot = binds[..used].iter().position(|other| *other == bind);
        let slot = slot.unwrap_or(used);
        used = used.max(slot + 1);
        binds[slot] = bind;
        weights[slot] += f32::from(weight);
    }
    Influence {
        binds,
        weights: normalize(weights),
    }
}

fn simpler(mesh: &Mesh, error: f32) -> (Mesh, Vec<u32>) {
    let every = || (mesh.clone(), (0..mesh.vertices.len() as u32).collect());
    let bytes = bytemuck::cast_slice(&mesh.vertices);
    let Ok(positions) = meshopt::VertexDataAdapter::new(bytes, size_of::<Vertex>(), 0) else {
        return every();
    };
    if error <= 0.0 || mesh.indices.is_empty() || mesh.check().is_err() {
        return every();
    }
    let normals: Vec<f32> = mesh
        .vertices
        .iter()
        .flat_map(|vertex| decode_normal(vertex.normal))
        .collect();
    let indices = meshopt::simplify_with_attributes_and_locks(
        &mesh.indices,
        &positions,
        &normals,
        &[NORMAL_WEIGHT; 3],
        size_of::<Vec3>(),
        &vec![false; mesh.vertices.len()],
        0,
        error,
        meshopt::SimplifyOptions::ErrorAbsolute | meshopt::SimplifyOptions::Prune,
        None,
    );
    if indices.is_empty() {
        return every();
    }
    compact_from(mesh, &indices)
}

pub fn reduce_rig(parts: &[RigPart], skeleton: &Skeleton, reduction: &Reduction) -> Reduced {
    let places = places(skeleton);
    let reaches = limbs(parts, skeleton, &places);
    let kept = kept_joints(skeleton, &reaches, reduction.least_limb);
    let (skeleton, joints, moved) = thin(skeleton, &places, &kept);
    let parts = parts.iter().map(|part| {
        let (mesh, sources) = simpler(&part.mesh, reduction.error);
        let sources = || sources.iter().map(|source| *source as usize);
        RigPart {
            material: part.material,
            mesh,
            influences: sources()
                .map(|source| follow(&part.influences[source], &moved))
                .collect(),
            first_morph: part.first_morph,
            morphs: part
                .morphs
                .iter()
                .map(|morph| sources().map(|source| morph[source]).collect())
                .collect(),
        }
    });
    Reduced {
        parts: parts.collect(),
        skeleton,
        joints,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Local, encode_normal};
    use std::f32::consts::TAU;

    fn arm() -> (RigPart, Skeleton) {
        let lengths = [0.0, 1.0, 1.0, 0.1];
        let joints = lengths.iter().enumerate().map(|(index, length)| Joint {
            name: index.to_string(),
            parent: index.checked_sub(1),
            rest: Local {
                position: Vec3::Y * *length,
                ..Local::IDENTITY
            },
        });
        let starts = [0.0, 1.0, 2.0, 2.1];
        let binds = starts.iter().enumerate().map(|(joint, start)| Bind {
            joint,
            inverse: Affine3A::from_translation(-Vec3::Y * *start),
        });
        let skeleton = Skeleton {
            joints: joints.collect(),
            binds: binds.collect(),
            morphs: Vec::new(),
        };
        let (rings, sides) = (44u32, 24u32);
        let mut mesh = Mesh::default();
        let mut influences = Vec::new();
        for ring in 0..=rings {
            let up = ring as f32 / rings as f32 * 2.2;
            let bone = starts.iter().rposition(|start| *start <= up + 1e-4).unwrap() as u16;
            for side in 0..sides {
                let angle = side as f32 / sides as f32 * TAU;
                let out = Vec3::new(angle.cos(), 0.0, angle.sin());
                mesh.vertices.push(Vertex {
                    position: (out * 0.1 + Vec3::Y * up).to_array(),
                    normal: encode_normal(out.to_array()),
                    uv: [0.0; 2],
                });
                influences.push(Influence {
                    binds: [bone, 0, 0, 0],
                    weights: [u16::MAX, 0, 0, 0],
                });
            }
        }
        for ring in 0..rings {
            for side in 0..sides {
                let next = (side + 1) % sides;
                let [a, b] = [ring * sides + side, ring * sides + next];
                let [c, d] = [a + sides, b + sides];
                mesh.indices.extend([a, c, b, b, c, d]);
            }
        }
        let part = RigPart {
            material: 0,
            mesh,
            influences,
            first_morph: 0,
            morphs: Vec::new(),
        };
        (part, skeleton)
    }

    #[test]
    fn small_limbs_join_their_parent_and_stay_in_place() {
        let (part, skeleton) = arm();
        let reduction = Reduction {
            error: 0.01,
            least_limb: 0.3,
        };
        let reduced = reduce_rig(std::slice::from_ref(&part), &skeleton, &reduction);
        assert_eq!(reduced.joints, [0, 1]);
        assert_eq!(reduced.skeleton.joints[1].parent, Some(0));
        let mesh = &reduced.parts[0].mesh;
        assert!(mesh.triangle_count() * 3 < part.mesh.triangle_count());
        assert_eq!(mesh.vertices.len(), reduced.parts[0].influences.len());
        let places = places(&reduced.skeleton);
        for bind in &reduced.skeleton.binds {
            let rest = places[bind.joint] * bind.inverse;
            assert!(rest.abs_diff_eq(Affine3A::IDENTITY, 1e-5));
        }
        for influence in &reduced.parts[0].influences {
            assert!(usize::from(influence.binds[0]) < reduced.skeleton.binds.len());
            assert_eq!(influence.weights[0], u16::MAX);
        }
    }

    #[test]
    fn nothing_changes_without_an_allowance() {
        let (part, skeleton) = arm();
        let reduction = Reduction {
            error: 0.0,
            least_limb: 0.0,
        };
        let reduced = reduce_rig(std::slice::from_ref(&part), &skeleton, &reduction);
        assert_eq!(reduced.joints, [0, 1, 2, 3]);
        assert_eq!(reduced.parts[0].mesh.indices, part.mesh.indices);
        assert_eq!(reduced.parts[0].influences, part.influences);
    }
}
