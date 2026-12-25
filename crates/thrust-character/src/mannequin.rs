use crate::gaits::{Body, RUN, WALK};
use crate::solid::{bar, melt, solid};
use thrust_asset::{Bind, Clip, Influence, Joint, Local, Mesh, RigPart, Skeleton};
use thrust_core::Result;
use thrust_core::math::{Affine3A, Quat, Vec3, vec3};
use thrust_physics::Bone;
use thrust_scene::{Material, SceneMesh, Skin, SkinPart};

const CELL: f32 = 0.016;
const FINE: f32 = 0.0078;
pub(crate) const SOLE: f32 = 0.09;

struct Part {
    name: &'static str,
    parent: Option<usize>,
    start: Vec3,
    end: Vec3,
    radius: f32,
    mass: f32,
    swing: [[f32; 2]; 2],
}

pub struct Mannequin {
    pub skeleton: Skeleton,
    pub shell: (Mesh, SkinPart),
    pub joints: (Mesh, SkinPart),
    parts: Vec<Part>,
}

fn even(most: f32) -> [[f32; 2]; 2] {
    [[-most, most]; 2]
}

fn parts() -> Vec<Part> {
    let mut parts: Vec<Part> = Vec::new();
    let mut add = |name, parent: &str, [start, end]: [Vec3; 2], radius, mass, swing| {
        parts.push(Part {
            name,
            parent: parts.iter().position(|part| part.name == parent),
            start,
            end,
            radius,
            mass,
            swing,
        });
    };
    let up = |low: f32, high: f32| [vec3(0.0, low, 0.0), vec3(0.0, high, 0.0)];
    add("hips", "", up(0.96, 1.04), 0.12, 13.0, even(0.0));
    add("spine", "hips", up(1.08, 1.2), 0.1, 11.0, even(0.45));
    add("chest", "spine", up(1.26, 1.42), 0.12, 15.0, even(0.3));
    add("neck", "chest", up(1.51, 1.57), 0.05, 1.5, even(0.35));
    add("head", "neck", up(1.6, 1.71), 0.095, 4.5, even(0.4));
    let knee = [[-0.05, 2.3], [-0.05, 0.05]];
    let elbow = [[-2.4, 0.05], [-0.1, 0.1]];
    let sides = [
        (1.0, ["thigh_l", "shin_l", "foot_l", "arm_l", "fore_l", "hand_l"]),
        (-1.0, ["thigh_r", "shin_r", "foot_r", "arm_r", "fore_r", "hand_r"]),
    ];
    for (side, [thigh, shin, foot, arm, fore, hand]) in sides {
        let at = |x: f32, y: f32, z: f32| vec3(side * x, y, z);
        let ankle = at(0.105, SOLE, -0.02);
        add(
            thigh,
            "hips",
            [at(0.095, 0.93, 0.0), at(0.1, 0.51, 0.005)],
            0.07,
            9.0,
            even(1.0),
        );
        add(shin, thigh, [at(0.1, 0.51, 0.005), ankle], 0.05, 4.5, knee);
        add(foot, shin, [ankle, at(0.11, 0.045, 0.12)], 0.04, 1.2, even(0.4));
        add(
            arm,
            "chest",
            [at(0.185, 1.44, -0.01), at(0.25, 1.17, -0.015)],
            0.045,
            2.4,
            even(1.4),
        );
        add(
            fore,
            arm,
            [at(0.25, 1.17, -0.015), at(0.3, 0.93, 0.015)],
            0.036,
            1.6,
            elbow,
        );
        add(
            hand,
            fore,
            [at(0.3, 0.93, 0.015), at(0.315, 0.84, 0.03)],
            0.032,
            0.5,
            even(0.5),
        );
    }
    parts
}

fn hand(place: Vec3) -> f32 {
    let palm = bar(
        place * vec3(1.45, 1.0, 1.0),
        (vec3(0.445, 0.9, 0.018), 0.036),
        (vec3(0.462, 0.855, 0.027), 0.038),
    );
    let mut whole = palm / 1.2;
    for finger in 0..4 {
        let along = 0.0 + finger as f32 * 0.0205;
        let knuckle = vec3(0.3175, 0.836, 0.058 - along);
        let middle = knuckle + vec3(0.0, -0.036, 0.002);
        let tip = middle + vec3(-0.013, -0.03, 0.002);
        let bent =
            bar(place, (knuckle, 0.0098), (middle, 0.0092)).min(bar(place, (middle, 0.0092), (tip, 0.008)));
        whole = melt(whole, bent, 0.012);
    }
    let thumb = [
        vec3(0.305, 0.89, 0.045),
        vec3(0.3, 0.85, 0.075),
        vec3(0.296, 0.822, 0.083),
    ];
    let first = bar(place, (thumb[0], 0.014), (thumb[1], 0.0115));
    melt(
        whole,
        first.min(bar(place, (thumb[1], 0.0115), (thumb[2], 0.009))),
        0.015,
    )
}

fn shell(name: &str, place: Vec3) -> f32 {
    let round = |center: Vec3, radius: f32| place.distance(center) - radius;
    let flat = place * vec3(1.0, 1.0, 1.25);
    match name {
        "hips" => {
            let belt = bar(
                flat,
                (vec3(-0.055, 1.005, 0.0), 0.095),
                (vec3(0.055, 1.005, 0.0), 0.095),
            );
            let seat = [-1.0, 1.0].map(|side| round(vec3(side * 0.055, 0.955, -0.03), 0.082));
            melt(belt, seat[0].min(seat[1]), 0.05)
        }
        "chest" => {
            let top = bar(flat, (vec3(-0.085, 1.4, 0.0), 0.1), (vec3(0.085, 1.4, 0.0), 0.1));
            let ribs = bar(
                flat,
                (vec3(0.0, 1.36, 0.01), 0.13),
                (vec3(0.0, 1.26, 0.01), 0.112),
            );
            melt(top, ribs, 0.07)
        }
        "head" => {
            let skull = round(vec3(0.0, 1.715, -0.012), 0.093);
            let face = bar(
                place,
                (vec3(0.0, 1.69, 0.018), 0.075),
                (vec3(0.0, 1.635, 0.034), 0.05),
            );
            melt(skull, face, 0.06)
        }
        "thigh" => bar(
            place,
            (vec3(0.103, 0.87, 0.0), 0.08),
            (vec3(0.1, 0.58, 0.005), 0.055),
        ),
        "shin" => {
            let bone = bar(
                place,
                (vec3(0.1, 0.445, 0.0), 0.05),
                (vec3(0.104, 0.165, -0.016), 0.034),
            );
            melt(bone, round(vec3(0.1, 0.37, -0.024), 0.045), 0.06)
        }
        "foot" => {
            let sole = bar(
                place,
                (vec3(0.105, 0.048, -0.045), 0.044),
                (vec3(0.113, 0.03, 0.13), 0.036),
            );
            melt(sole, round(vec3(0.106, 0.07, 0.01), 0.04), 0.04).max(-place.y)
        }
        "arm" => {
            let cap = round(vec3(0.196, 1.435, -0.01), 0.062);
            let bone = bar(
                place,
                (vec3(0.205, 1.385, -0.012), 0.05),
                (vec3(0.238, 1.225, -0.015), 0.039),
            );
            melt(cap, bone, 0.03)
        }
        "fore" => bar(
            place,
            (vec3(0.258, 1.13, -0.01), 0.04),
            (vec3(0.293, 0.965, 0.01), 0.027),
        ),
        "hand" => hand(place),
        _ => f32::MAX,
    }
}

fn rigid(skin: &mut SkinPart, bone: usize, count: usize) {
    let own = Influence {
        binds: [bone as u16, 0, 0, 0],
        weights: [u16::MAX, 0, 0, 0],
    };
    skin.influences.extend(std::iter::repeat_n(own, count));
}

fn mirrored(mut mesh: Mesh) -> Mesh {
    for vertex in &mut mesh.vertices {
        vertex.position[0] = -vertex.position[0];
        let mut normal = thrust_asset::decode_normal(vertex.normal);
        normal[0] = -normal[0];
        vertex.normal = thrust_asset::encode_normal(normal);
    }
    mesh.indices
        .as_chunks_mut::<3>()
        .0
        .iter_mut()
        .for_each(|corners| corners.swap(0, 1));
    mesh
}

fn shells(parts: &[Part]) -> (Mesh, SkinPart) {
    let (mut mesh, mut skin) = (Mesh::default(), SkinPart::default());
    let regions = [
        ("hips", vec3(-0.19, 0.84, -0.14), vec3(0.19, 1.13, 0.12), CELL),
        ("chest", vec3(-0.22, 1.12, -0.13), vec3(0.22, 1.53, 0.14), CELL),
        (
            "head",
            vec3(-0.12, 1.55, -0.13),
            vec3(0.12, 1.83, 0.12),
            CELL * 0.8,
        ),
        ("thigh", vec3(0.0, 0.5, -0.11), vec3(0.21, 0.98, 0.11), CELL),
        ("shin", vec3(0.03, 0.1, -0.1), vec3(0.18, 0.52, 0.08), CELL),
        (
            "foot",
            vec3(0.04, -0.03, -0.12),
            vec3(0.18, 0.14, 0.2),
            CELL * 0.8,
        ),
        ("arm", vec3(0.1, 1.16, -0.1), vec3(0.3, 1.53, 0.08), CELL),
        ("fore", vec3(0.19, 0.91, -0.08), vec3(0.35, 1.2, 0.07), CELL * 0.8),
        ("hand", vec3(0.25, 0.73, -0.05), vec3(0.37, 0.95, 0.12), FINE),
    ];
    for (name, low, high, cell) in regions {
        let piece = solid(|place| shell(name, place), low, high, cell);
        let find = |wanted: &str| parts.iter().position(|part| part.name == wanted);
        if let Some(bone) = find(name) {
            rigid(&mut skin, bone, piece.vertices.len());
            mesh.append(&piece);
            continue;
        }
        let other = mirrored(piece.clone());
        for (side, piece) in [("l", piece), ("r", other)] {
            if let Some(bone) = find(&format!("{name}_{side}")) {
                rigid(&mut skin, bone, piece.vertices.len());
                mesh.append(&piece);
            }
        }
    }
    (mesh, skin)
}

fn inner(parts: &[Part]) -> (Mesh, SkinPart) {
    let core = |place: Vec3| {
        let side = vec3(place.x.abs(), place.y, place.z);
        let flat = place * vec3(1.0, 1.0, 1.15);
        let waist = bar(flat, (vec3(0.0, 1.0, 0.0), 0.085), (vec3(0.0, 1.32, 0.0), 0.09));
        let neck = bar(
            place,
            (vec3(0.0, 1.42, -0.01), 0.055),
            (vec3(0.0, 1.65, 0.0), 0.045),
        );
        let ball = |x: f32, y: f32, z: f32, radius: f32| side.distance(vec3(x, y, z)) - radius;
        let limb = |from: (f32, f32, f32, f32), to: (f32, f32, f32, f32)| {
            bar(
                side,
                (vec3(from.0, from.1, from.2), from.3),
                (vec3(to.0, to.1, to.2), to.3),
            )
        };
        let shapes = [
            waist,
            neck,
            limb((0.09, 1.0, 0.0, 0.06), (0.1, 0.51, 0.005, 0.047)),
            limb((0.1, 0.51, 0.005, 0.036), (0.105, 0.09, -0.02, 0.024)),
            limb((0.1, 1.43, -0.005, 0.05), (0.185, 1.44, -0.01, 0.05)),
            limb((0.185, 1.44, -0.01, 0.034), (0.25, 1.17, -0.015, 0.034)),
            limb((0.25, 1.17, -0.015, 0.034), (0.3, 0.92, 0.015, 0.018)),
            ball(0.1, 0.51, 0.012, 0.052),
        ];
        shapes.into_iter().fold(f32::MAX, f32::min)
    };
    let mesh = solid(core, vec3(-0.36, 0.03, -0.14), vec3(0.36, 1.71, 0.14), CELL);
    let influence = |place: &[f32; 3]| {
        let place = Vec3::from_array(*place);
        let near = |part: &Part| {
            let foreign =
                part.name.ends_with("_l") && place.x < 0.0 || part.name.ends_with("_r") && place.x > 0.0;
            let far = bar(place, (part.start, 0.0), (part.end, 0.0));
            if foreign { f32::MAX } else { far }
        };
        let mut nearest = [(f32::MAX, 0usize); 2];
        for (bone, part) in parts.iter().enumerate() {
            let own = (near(part), bone);
            if own.0 < nearest[0].0 {
                nearest = [own, nearest[0]];
            } else if own.0 < nearest[1].0 {
                nearest[1] = own;
            }
        }
        let related = parts[nearest[0].1].parent == Some(nearest[1].1)
            || parts[nearest[1].1].parent == Some(nearest[0].1);
        let gap = ((nearest[1].0 - nearest[0].0) / 0.06).clamp(0.0, 1.0);
        let share = if related {
            0.5 * (1.0 - gap * gap * (3.0 - 2.0 * gap))
        } else {
            0.0
        };
        let second = (share * f32::from(u16::MAX)) as u16;
        Influence {
            binds: [nearest[0].1 as u16, nearest[1].1 as u16, 0, 0],
            weights: [u16::MAX - second, second, 0, 0],
        }
    };
    let influences = mesh
        .vertices
        .iter()
        .map(|vertex| influence(&vertex.position))
        .collect();
    let skin = SkinPart {
        influences,
        ..SkinPart::default()
    };
    (mesh, skin)
}

impl Mannequin {
    pub fn new() -> Self {
        let parts = parts();
        let skeleton = Self::bare(&parts);
        Self {
            shell: shells(&parts),
            joints: inner(&parts),
            skeleton,
            parts,
        }
    }

    pub fn without_meshes() -> Self {
        let parts = parts();
        Self {
            skeleton: Self::bare(&parts),
            shell: Default::default(),
            joints: Default::default(),
            parts,
        }
    }

    fn bare(parts: &[Part]) -> Skeleton {
        let joints = parts.iter().map(|part| Joint {
            name: part.name.to_owned(),
            parent: part.parent,
            rest: Local {
                position: part.start - part.parent.map_or(Vec3::ZERO, |parent| parts[parent].start),
                ..Local::IDENTITY
            },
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

    pub fn bones(&self) -> Vec<Bone> {
        let bone = |part: &Part| Bone {
            parent: part.parent,
            place: (Quat::IDENTITY, part.start),
            end: part.end,
            radius: part.radius,
            mass: part.mass,
            swing: part.swing,
            twist: 0.4,
            friction: 1.5,
        };
        self.parts.iter().map(bone).collect()
    }

    pub fn materials() -> [Material; 2] {
        let plain = |color, roughness| Material {
            color,
            roughness,
            ..Material::default()
        };
        [plain([0.72, 0.73, 0.75], 0.42), plain([0.06, 0.065, 0.075], 0.6)]
    }

    pub fn scene_mesh(&self, materials: [usize; 2]) -> SceneMesh {
        SceneMesh {
            parts: vec![
                (materials[0], self.shell.0.clone()),
                (materials[1], self.joints.0.clone()),
            ],
            flexible: false,
        }
    }

    pub fn clips(&self) -> Result<[Clip; 3]> {
        let body = Body::of(&self.skeleton)?;
        Ok([
            body.idle(&self.skeleton),
            body.stride(&self.skeleton, &WALK),
            body.stride(&self.skeleton, &RUN),
        ])
    }

    pub fn rig_parts(&self, materials: [usize; 2]) -> Vec<RigPart> {
        let parts = materials.into_iter().zip([&self.shell, &self.joints]);
        let part = |(material, (mesh, skin)): (usize, &(Mesh, SkinPart))| RigPart {
            material,
            mesh: mesh.clone(),
            influences: skin.influences.clone(),
            first_morph: skin.first_morph,
            morphs: skin.morphs.clone(),
        };
        parts.map(part).collect()
    }

    pub fn skin(&self, mesh: usize) -> Skin {
        Skin {
            mesh,
            bones: self.parts.len(),
            morphs: 0,
            parts: vec![self.shell.1.clone(), self.joints.1.clone()],
        }
    }
}

impl Default for Mannequin {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_vertex_follows_a_bone_and_the_mesh_stays_small() {
        let body = Mannequin::new();
        for (mesh, skin) in [&body.shell, &body.joints] {
            assert_eq!(mesh.vertices.len(), skin.influences.len());
            for influence in &skin.influences {
                let sum: u32 = influence.weights.iter().map(|weight| u32::from(*weight)).sum();
                assert_eq!(sum, u32::from(u16::MAX));
                assert!(usize::from(influence.binds[0]) < body.skeleton.binds.len());
            }
        }
        let triangles = (body.shell.0.indices.len() + body.joints.0.indices.len()) / 3;
        assert!((10_000..80_000).contains(&triangles), "{triangles}");
        let top = body.shell.0.vertices.iter().map(|vertex| vertex.position[1]);
        let (low, high) = top.fold((f32::MAX, f32::MIN), |(low, high), y| (low.min(y), high.max(y)));
        assert!(low.abs() < 0.005 && (1.78..1.84).contains(&high), "{low} {high}");
    }
}
