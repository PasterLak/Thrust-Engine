mod figure;
#[path = "../support/mod.rs"]
mod support;

use std::time::Instant;
use support::{Stage, Timing, colored, floor};
use thrust_animation::{
    Bumper, Cue, Gaze, Goal, Ground, Motion as Clips, Player, Pose, SpringDesc, Springs, Stance, State,
};
use thrust_asset::{Mesh, Skeleton};
use thrust_core::math::{Affine3A, Quat, Vec2, Vec3, Vec3A, vec3};
use thrust_core::{Error, Result};
use thrust_physics::{Bone, Place, Ragdoll, RigidBodies};
use thrust_render::{
    Instance, InstanceId, MaterialId, MeshId, Motion, SceneDesc, SceneMesh, Skin, Visibility,
};

const PEOPLE: usize = 4;
const FIRST: usize = 9;
const FRAMES: usize = 300;
const DELTA: f32 = 1.0 / 60.0;
const HIT: usize = 60;
const CALM: usize = 130;
const RISE: usize = 210;
const STAIRS: [(Vec3, Vec3); 7] = [
    (vec3(-1.6, 0.06, 1.0), vec3(0.6, 0.06, 0.2)),
    (vec3(-1.6, 0.06, -0.4), vec3(0.6, 0.06, 0.15)),
    (vec3(-1.6, 0.1, -1.0), vec3(0.6, 0.1, 0.3)),
    (vec3(0.02, 0.08, 0.0), vec3(0.12, 0.08, 0.25)),
    (vec3(2.6, 0.2, 0.55), vec3(0.7, 0.2, 0.2)),
    (vec3(-1.6, 0.05, 1.9), vec3(0.6, 0.05, 0.25)),
    (vec3(-1.6, 0.08, -2.0), vec3(0.6, 0.08, 0.3)),
];
const BALL: Vec3 = vec3(1.9, 1.5, 0.35);

fn block(half: Vec3) -> SceneMesh {
    let mut mesh = Mesh::default();
    for axis in 0..3 {
        for side in [-1.0, 1.0] {
            let mut normal = Vec3::ZERO;
            normal[axis] = side;
            let across = vec3(normal.y, normal.z, normal.x);
            let along = normal.cross(across);
            let corner = |a: f32, b: f32| ((normal + across * a + along * b) * half).to_array();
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
        parts: vec![(MaterialId(6), mesh)],
        flexible: false,
    }
}

fn scene(parts: &[figure::Part], places: &[Affine3A]) -> SceneDesc {
    let still = |mesh, transform| Instance {
        mesh,
        transform,
        visibility: Visibility::Solid,
        motion: Motion::Still,
    };
    let mut meshes = vec![floor(5, 30.0)];
    let mut instances = vec![still(MeshId(0), Affine3A::IDENTITY)];
    for (center, half) in STAIRS {
        instances.push(still(MeshId(meshes.len()), Affine3A::from_translation(center)));
        meshes.push(block(half));
    }
    instances.push(still(MeshId(meshes.len()), Affine3A::from_translation(BALL)));
    meshes.push(block(Vec3::splat(0.05)));
    let skinned = figure::meshes(parts, 5);
    let body = meshes.len();
    let mut skins = Vec::new();
    let mut surfaces = Vec::new();
    for (material, (mesh, skin)) in skinned.into_iter().enumerate() {
        surfaces.push((MaterialId(material), mesh));
        skins.push(skin);
    }
    meshes.push(SceneMesh {
        parts: surfaces,
        flexible: false,
    });
    instances.extend(places.iter().map(|place| Instance {
        motion: Motion::Guided,
        ..still(MeshId(body), *place)
    }));
    SceneDesc {
        materials: vec![
            colored([0.12, 0.3, 0.5], 0.8),
            colored([0.1, 0.1, 0.13], 0.8),
            colored([0.72, 0.45, 0.33], 0.55),
            colored([0.3, 0.14, 0.07], 0.5),
            colored([0.25, 0.1, 0.04], 0.45),
            colored([0.45, 0.46, 0.48], 0.9),
            colored([0.75, 0.5, 0.25], 0.8),
        ],
        meshes,
        instances,
        skins: vec![Skin {
            mesh: MeshId(body),
            bones: parts.len(),
            morphs: 0,
            parts: skins,
        }],
        ..SceneDesc::default()
    }
}

struct Person {
    place: Affine3A,
    pose: Pose,
    player: Player,
    stance: Stance,
    springs: Springs,
}

struct Doll {
    person: usize,
    falls: bool,
    ragdoll: Ragdoll,
    now: Vec<Place>,
    before: Vec<Place>,
    turns: Vec<Quat>,
}

impl Doll {
    fn new(person: usize, falls: bool, bones: &[Bone], bodies: &mut RigidBodies) -> Self {
        let places: Vec<_> = bones.iter().map(|bone| bone.place).collect();
        Self {
            person,
            falls,
            ragdoll: bodies.add_ragdoll(bones),
            now: places.clone(),
            before: places,
            turns: vec![Quat::IDENTITY; bones.len()],
        }
    }

    fn remember(&mut self, person: &mut Person, skeleton: &Skeleton) {
        std::mem::swap(&mut self.before, &mut self.now);
        person.pose.place(skeleton);
        for (joint, place) in self.now.iter_mut().enumerate() {
            let world = person.place * person.pose.joint(joint).copied().unwrap_or_default();
            let (_, turn, middle) = world.to_scale_rotation_translation();
            *place = (turn, middle);
            self.turns[joint] = turn;
        }
    }

    fn play(&mut self, skeleton: &Skeleton, person: &mut Person, bodies: &mut RigidBodies, frame: usize) {
        let end = if self.falls { RISE } else { CALM };
        if frame < HIT || frame >= end {
            if frame == end {
                bodies.stow(&mut self.ragdoll);
            }
            self.remember(person, skeleton);
            return;
        }
        if frame == HIT {
            bodies.fall(&mut self.ragdoll, &self.now, &self.before, DELTA);
            let chest = self.ragdoll.bodies()[2];
            let blow = if self.falls {
                vec3(3.0, 10.0, 60.0)
            } else {
                vec3(-25.0, 0.0, -30.0)
            };
            bodies.kick(chest, self.now[2].1 + Vec3::Y * 0.1, blow);
        }
        if self.falls {
            let limp = (1.0 - (frame - HIT) as f32 / 40.0).max(0.0);
            bodies.flex(&self.ragdoll, &self.turns, limp * 200.0);
        } else {
            self.remember(person, skeleton);
            bodies.hold(self.ragdoll.bodies()[0], self.now[0].0, self.now[0].1);
            bodies.flex(&self.ragdoll, &self.turns, 900.0);
        }
        let back = person.place.inverse();
        let mut shown = person.pose.clone();
        for (joint, body) in self.ragdoll.bodies().iter().enumerate() {
            let (_, turn, place) = bodies.shown(*body).to_scale_rotation_translation();
            shown.put(skeleton, joint, back.transform_point3(place), turn);
        }
        let share = if self.falls {
            1.0
        } else {
            ((end - frame) as f32 / 20.0).min(1.0)
        };
        person.pose.blend(&shown, share);
        if self.falls && frame + 1 == end {
            let hips = person.pose.joints[0].position * vec3(1.0, 0.0, 1.0);
            person.place.translation += Vec3A::from(hips);
            person.pose.joints[0].position -= hips;
            person.player.resume(&person.pose, 0, 1.2);
            person.stance.reset();
        }
    }
}

fn ground(place: &Affine3A, foot: Vec3) -> Option<Ground> {
    let point = place.transform_point3(foot);
    let on = |(center, half): &&(Vec3, Vec3)| {
        let out = (point - *center).abs() - *half;
        out.x < 0.0 && out.z < 0.04
    };
    let height = STAIRS
        .iter()
        .filter(on)
        .map(|(center, half)| center.y + half.y)
        .fold(0.0, f32::max);
    Some(Ground {
        height,
        normal: Vec3::Y,
    })
}

fn people(skeleton: &Skeleton) -> Result<Vec<Person>> {
    let (tail, legs) = (figure::joint(skeleton, "tail_0")?, figure::legs(skeleton)?);
    let hair = SpringDesc {
        stiffness: 7.0,
        damping: 0.3,
        gravity: 9.8,
        radius: 0.03,
    };
    let bumpers = [
        (
            figure::joint(skeleton, "chest")?,
            [Vec3::ZERO, Vec3::Y * 0.15],
            0.14,
        ),
        (
            figure::joint(skeleton, "head")?,
            [Vec3::ZERO, Vec3::Y * 0.12],
            0.1,
        ),
    ];
    let bumpers = bumpers.map(|(joint, ends, radius)| Bumper { joint, ends, radius });
    let places = [
        vec3(-1.6, 0.0, -2.2),
        vec3(0.0, 0.0, 0.0),
        vec3(1.3, 0.0, 0.0),
        vec3(2.7, 0.0, -0.9),
    ];
    let motions = [
        State {
            motion: Clips::Line(vec![(0.0, 0), (1.3, 1)]),
            speed: 1.0,
            looped: true,
        },
        State {
            motion: Clips::Clip(0),
            speed: 1.0,
            looped: true,
        },
    ];
    Ok(places
        .iter()
        .enumerate()
        .map(|(index, place)| {
            let cue = Cue {
                clip: 1,
                time: 0.01,
                name: 1,
            };
            let mut player = Player::new(skeleton, motions.to_vec(), vec![cue], Some(0));
            player.aim(Vec2::X * 1.3);
            if index != 0 && index != 3 {
                player.start(1, 0.0, 0.0);
            }
            Person {
                place: Affine3A::from_translation(*place),
                pose: Pose::rest(skeleton),
                player,
                stance: Stance::new(skeleton, 0, &legs),
                springs: Springs::new(skeleton, &[tail], hair, bumpers.to_vec()),
            }
        })
        .collect())
}

fn main() -> Result<()> {
    let mut stage = Stage::new("people")?;
    let parts = figure::parts();
    let skeleton = figure::skeleton(&parts);
    let find = |name: &str| figure::joint(&skeleton, name);
    let clips = [
        figure::stride(&skeleton, 0.0, 1.2)?,
        figure::stride(&skeleton, 1.3, 1.0)?,
    ];
    let hand = figure::limb(&skeleton, "hand_l", Vec3::NEG_Z)?;
    let shares = [(find("chest")?, 0.2), (find("neck")?, 0.3), (find("head")?, 0.5)];
    let gaze =
        Gaze::new(&skeleton, &shares, Vec3::Z).ok_or_else(|| Error::new("people.gaze", "no joints"))?;
    let mut people = people(&skeleton)?;
    let mut bodies = RigidBodies::new(0.2, 1.7);
    bodies.add_wall(vec3(0.0, -0.5, 0.0), vec3(30.0, 0.5, 30.0), 0.0);
    for (center, half) in STAIRS {
        bodies.add_wall(center, half, 0.0);
    }
    let bones = figure::bones(&parts);
    let mut dolls =
        [(1, false), (3, true)].map(|(person, falls)| Doll::new(person, falls, &bones, &mut bodies));
    let places: Vec<_> = people.iter().map(|person| person.place).collect();
    stage.load(&scene(&parts, &places))?;
    stage.eye = vec3(3.2, 1.9, 4.6);
    stage.target = vec3(0.7, 0.75, -0.3);
    let (mut spent, mut steps, mut timing) = (0.0, 0, Timing::default());
    for frame in 0..FRAMES {
        let start = Instant::now();
        bodies.advance(DELTA, None, |_, _| {});
        for (index, person) in people.iter_mut().enumerate() {
            let doll = dolls.iter_mut().find(|doll| doll.person == index);
            let lies = doll.as_ref().is_some_and(|doll| doll.falls && frame >= HIT);
            if !lies || frame >= RISE {
                let step = person
                    .player
                    .advance(&skeleton, &clips, DELTA, &mut person.pose, |_| steps += 1);
                let turn = person.place.matrix3 * Vec3A::from(step.offset);
                person.place.translation += turn;
                let place = person.place;
                person
                    .pose
                    .stand(&skeleton, &mut person.stance, DELTA, |foot| ground(&place, foot));
            }
            if let Some(doll) = doll {
                doll.play(&skeleton, person, &mut bodies, frame);
            }
            let target = person.place.inverse().transform_point3(BALL);
            if index == 2 {
                person.pose.look(&skeleton, &gaze, target, 1.0);
                let goal = Goal {
                    bend: Some(vec3(1.0, -1.0, -0.5)),
                    ..Goal::at(target - vec3(0.02, 0.1, 0.06))
                };
                person.pose.reach(&skeleton, &hand, &goal);
            }
            if index == 1 {
                person.pose.look(&skeleton, &gaze, target, 1.0);
            }
            person
                .pose
                .sway(&skeleton, &mut person.springs, &person.place, DELTA);
        }
        spent += start.elapsed().as_secs_f32() * 1e6;
        for (index, person) in people.iter_mut().enumerate() {
            let instance = FIRST + index;
            stage.renderer.guide(InstanceId(instance), Some(person.place));
            if let Some(actor) = stage.renderer.actor(InstanceId(instance)) {
                person.pose.matrices(&skeleton, actor.bones);
            }
        }
        stage.draw(Some(&mut timing))?;
        if frame % 30 == 29 {
            stage.picture(&format!("people-{}", frame / 30))?;
        }
    }
    let each = spent / (FRAMES * PEOPLE) as f32;
    println!(
        "{PEOPLE} people of {} joints: {each:.1} microseconds each, {steps} steps heard",
        parts.len()
    );
    timing.report(&["skin", "skin_refit"]);
    let risen = people[3].place * people[3].pose.joint(0).copied().unwrap_or_default();
    if risen.translation.y < 0.8 || steps < 4 {
        return Err(Error::new(
            "people.motion",
            "a person did not get up or stood still",
        ));
    }
    stage.finish()
}
