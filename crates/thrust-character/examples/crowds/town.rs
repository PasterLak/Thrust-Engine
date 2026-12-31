use thrust_animation::{Act, Grade, PackedClip, Shell, TroupeDesc};
use thrust_asset::{Clip, Mesh, Reduction, RigPart, Skeleton, reduce_rig};
use thrust_character::{Mannequin, RUN, WALK};
use thrust_core::Result;
use thrust_core::math::{Affine3A, Quat, Vec3, vec3};
use thrust_scene::{
    GuiseRoom, Instance, Material, MaterialId, MeshId, Motion, SceneDesc, SceneMesh, Skin, Visibility,
};

pub const IDLE: usize = 0;
pub const SPEEDS: [f32; 3] = [0.0, WALK.speed, RUN.speed];
const SPACING: f32 = 1.5;
const TALL: f32 = 0.9;
const LEVELS: [Level; 4] = [
    Level::new(0.0, 0.0, 0.002, 12.0, 1),
    Level::new(0.006, 0.0, 0.004, 28.0, 1),
    Level::new(0.012, 0.15, 0.01, 80.0, 2),
    Level::new(0.022, 0.25, 0.03, 260.0, 3),
];

struct Level {
    error: f32,
    least_limb: f32,
    clip_error: f32,
    reach: f32,
    every: u32,
}

pub struct Body {
    pub grade: Grade,
    pub parts: Vec<RigPart>,
}

#[derive(Clone, Copy)]
pub struct Walker {
    pub place: Vec3,
    heading: f32,
    pub act: usize,
    pub phase: f32,
}

impl Level {
    const fn new(error: f32, least_limb: f32, clip_error: f32, reach: f32, every: u32) -> Self {
        Self {
            error,
            least_limb,
            clip_error,
            reach,
            every,
        }
    }
}

fn shell(skeleton: &Skeleton, parts: &[RigPart]) -> Shell {
    let mut shell = Shell::new(skeleton);
    for part in parts {
        shell.add(skeleton, &part.mesh, &part.influences);
    }
    shell
}

pub fn bodies(mannequin: &Mannequin, clips: &[Clip]) -> Result<Vec<Body>> {
    let parts = mannequin.rig_parts([0, 1]);
    let body = |level: &Level| {
        let reduction = Reduction {
            error: level.error,
            least_limb: level.least_limb,
        };
        let reduced = reduce_rig(&parts, &mannequin.skeleton, &reduction);
        let shell = shell(&reduced.skeleton, &reduced.parts);
        let pack = |clip: &Clip| {
            PackedClip::for_joints(clip, &reduced.skeleton, &reduced.joints, &shell, level.clip_error)
        };
        Ok(Body {
            grade: Grade {
                clips: clips.iter().map(pack).collect::<Result<_>>()?,
                skeleton: reduced.skeleton,
                reach: level.reach,
                every: level.every,
            },
            parts: reduced.parts,
        })
    };
    LEVELS.iter().map(body).collect()
}

pub fn troupe(bodies: &[Body], members: usize) -> TroupeDesc {
    TroupeDesc {
        members,
        own: 32,
        phases: 24,
        fade: 0.3,
        unseen: 25.0,
        radius: 1.1,
        acts: (0..SPEEDS.len()).map(|clip| Act { clip, speed: 1.0 }).collect(),
        grades: bodies.iter().map(|body| body.grade.clone()).collect(),
    }
}

fn floor(half: f32) -> SceneMesh {
    let mut mesh = Mesh::default();
    let corners = [
        [-half, 0.0, half],
        [half, 0.0, half],
        [half, 0.0, -half],
        [-half, 0.0, -half],
    ];
    let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    mesh.quad(corners, uvs, [0.0, 1.0, 0.0]);
    SceneMesh {
        parts: vec![(MaterialId(2), mesh)],
        flexible: false,
    }
}

pub fn scene(bodies: &[Body], desc: &TroupeDesc, alone: usize) -> SceneDesc {
    let mut materials = Mannequin::materials().to_vec();
    materials.push(Material {
        color: [0.42, 0.4, 0.37],
        roughness: 0.9,
        ..Material::default()
    });
    let still = |mesh, motion| Instance {
        mesh,
        transform: Affine3A::IDENTITY,
        visibility: Visibility::Solid,
        motion,
    };
    let mut meshes: Vec<_> = bodies
        .iter()
        .map(|body| SceneMesh {
            parts: body
                .parts
                .iter()
                .map(|part| (MaterialId(part.material), part.mesh.clone()))
                .collect(),
            flexible: false,
        })
        .collect();
    let mut instances = vec![still(MeshId(0), Motion::Guided); alone];
    instances.push(still(MeshId(meshes.len()), Motion::Still));
    meshes.push(floor(300.0));
    let skins = bodies.iter().enumerate();
    let guises = (0..bodies.len()).map(|mesh| GuiseRoom {
        mesh: MeshId(mesh),
        count: desc.guises(mesh),
    });
    SceneDesc {
        materials,
        meshes,
        instances,
        skins: skins
            .map(|(mesh, body)| Skin::new(MeshId(mesh), &body.grade.skeleton, &body.parts))
            .collect(),
        guises: if alone == 0 { guises.collect() } else { Vec::new() },
        crowd: if alone == 0 { desc.members } else { 0 },
        ..SceneDesc::default()
    }
}

fn noise(seed: usize) -> f32 {
    let mixed = (seed as u32).wrapping_mul(0x9e37_79b9) ^ 0x5bd1_e995;
    let mixed = (mixed ^ mixed >> 15).wrapping_mul(0x85eb_ca6b);
    ((mixed ^ mixed >> 13) & 0xffff) as f32 / 65536.0
}

pub fn half(members: usize) -> f32 {
    (members as f32).sqrt() * SPACING * 0.5
}

pub fn walkers(members: usize) -> Vec<Walker> {
    let side = (members as f32).sqrt().ceil() as usize;
    let walker = |index: usize| {
        let (column, row) = (index % side, index / side);
        let jitter = |seed: usize| (noise(index * 7 + seed) - 0.5) * 0.7;
        let place = vec3(
            (column as f32 + 0.5 + jitter(1)) * SPACING,
            0.0,
            (row as f32 + 0.5 + jitter(2)) * SPACING,
        );
        Walker {
            place: place - vec3(1.0, 0.0, 1.0) * half(members),
            heading: if column % 2 == 0 {
                0.0
            } else {
                std::f32::consts::PI
            },
            act: match noise(index * 7 + 3) {
                0.0..0.15 => IDLE,
                0.15..0.93 => 1,
                _ => 2,
            },
            phase: noise(index * 7 + 4),
        }
    };
    (0..members).map(walker).collect()
}

impl Walker {
    pub fn step(&mut self, half: f32, delta: f32) {
        self.place.z += SPEEDS[self.act] * delta * self.heading.cos();
        self.place.z = (self.place.z + half).rem_euclid(half * 2.0) - half;
    }

    pub fn matrix(&self) -> Affine3A {
        Affine3A::from_rotation_translation(Quat::from_rotation_y(self.heading), self.place)
    }

    pub fn center(&self) -> Vec3 {
        self.place + Vec3::Y * TALL
    }
}
