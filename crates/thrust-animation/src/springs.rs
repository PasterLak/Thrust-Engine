use crate::Pose;
use thrust_asset::Skeleton;
use thrust_core::math::{Affine3A, Quat, Vec3};

const RATE: f32 = 90.0;
const MOST_STEPS: f32 = 6.0;
const FARTHEST: f32 = 2.0;

#[derive(Clone, Copy, Debug)]
pub struct SpringDesc {
    pub stiffness: f32,
    pub damping: f32,
    pub gravity: f32,
    pub radius: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Bumper {
    pub joint: usize,
    pub ends: [Vec3; 2],
    pub radius: f32,
}

#[derive(Clone, Debug)]
struct Spring {
    joint: usize,
    parent: Option<usize>,
    tail: Vec3,
    head: Vec3,
    turn: Quat,
    place: Vec3,
    speed: Vec3,
}

#[derive(Clone, Debug)]
pub struct Springs {
    pub desc: SpringDesc,
    springs: Vec<Spring>,
    bumpers: Vec<Bumper>,
    placed: Vec<[Vec3; 2]>,
    fresh: bool,
}

impl Springs {
    pub fn new(skeleton: &Skeleton, roots: &[usize], desc: SpringDesc, bumpers: Vec<Bumper>) -> Self {
        let mut springs: Vec<Spring> = Vec::new();
        for (index, joint) in skeleton.joints.iter().enumerate() {
            let parent = springs
                .iter()
                .position(|spring| Some(spring.joint) == joint.parent);
            if parent.is_none() && !roots.contains(&index) {
                continue;
            }
            let children = || skeleton.joints.iter().filter(|child| child.parent == Some(index));
            let count = children().count();
            let tail = if count > 0 {
                children().map(|child| child.rest.position).sum::<Vec3>() / count as f32
            } else {
                joint.rest.rotation.inverse() * joint.rest.position
            };
            springs.push(Spring {
                joint: index,
                parent,
                tail,
                head: Vec3::ZERO,
                turn: Quat::IDENTITY,
                place: Vec3::ZERO,
                speed: Vec3::ZERO,
            });
        }
        springs.retain(|spring| spring.tail.length() > 1e-5);
        for index in 0..springs.len() {
            let parent = skeleton.joints[springs[index].joint].parent;
            springs[index].parent = springs[..index]
                .iter()
                .position(|spring| Some(spring.joint) == parent);
        }
        Self {
            desc,
            springs,
            placed: vec![[Vec3::ZERO; 2]; bumpers.len()],
            bumpers,
            fresh: true,
        }
    }

    pub fn reset(&mut self) {
        self.fresh = true;
    }

    fn push_out(&self, mut place: Vec3) -> Vec3 {
        for (bumper, [from, to]) in self.bumpers.iter().zip(&self.placed) {
            let way = *to - *from;
            let along = (place - *from).dot(way) / way.length_squared().max(1e-9);
            let out = place - (*from + way * along.clamp(0.0, 1.0));
            let (reach, distance) = (bumper.radius + self.desc.radius, out.length());
            if distance < reach && distance > 1e-6 {
                place += out * (reach / distance - 1.0);
            }
        }
        place
    }
}

impl Pose {
    pub fn sway(&mut self, skeleton: &Skeleton, springs: &mut Springs, actor: &Affine3A, delta: f32) {
        self.place(skeleton);
        for (bumper, placed) in springs.bumpers.iter().zip(&mut springs.placed) {
            let world = *actor * self.world_of(bumper.joint);
            *placed = bumper.ends.map(|end| world.transform_point3(end));
        }
        let (scale, turned, _) = actor.to_scale_rotation_translation();
        let steps = (delta * RATE).ceil().clamp(1.0, MOST_STEPS);
        let step = delta.min(MOST_STEPS / RATE) / steps;
        let SpringDesc {
            stiffness,
            damping,
            gravity,
            ..
        } = springs.desc;
        let pull = stiffness * stiffness * step;
        let hold = 1.0 / (1.0 + 2.0 * damping * stiffness * step + pull * step);
        for _ in 0..steps as usize {
            for index in 0..springs.springs.len() {
                let spring = &springs.springs[index];
                let (joint, old) = (spring.joint, spring.head);
                let local = self.joints[joint];
                let world = self.world_of(joint);
                let size = scale.x * world.matrix3.x_axis.length();
                let (head, above) = match spring.parent {
                    Some(parent) => {
                        let parent = &springs.springs[parent];
                        let size = size / local.scale.x.abs().max(1e-6);
                        let held = parent.turn * (local.position * size);
                        (parent.head + held, parent.turn)
                    }
                    None => (
                        actor.transform_point3(world.translation.into()),
                        turned * self.turn_above(skeleton, joint),
                    ),
                };
                let still = above * local.rotation;
                let arm = still * (spring.tail * size);
                let goal = head + arm;
                let far = old.distance_squared(head) > FARTHEST * FARTHEST;
                let (mut place, mut speed) = (spring.place, spring.speed);
                if springs.fresh || far {
                    (place, speed) = (goal, Vec3::ZERO);
                }
                let start = place;
                speed = (speed + (goal - place) * pull - Vec3::Y * (gravity * step)) * hold;
                place += speed * step;
                let length = arm.length();
                for _ in 0..2 {
                    place = springs.push_out(place);
                    place = head + (place - head).normalize_or(arm / length) * length;
                }
                let spring = &mut springs.springs[index];
                spring.speed = if step > 0.0 { (place - start) / step } else { speed };
                (spring.head, spring.place) = (head, place);
                let arc = Quat::from_rotation_arc(arm / length, (place - head) / length);
                spring.turn = (arc * still).normalize();
            }
            springs.fresh = false;
        }
        for index in 0..springs.springs.len() {
            let spring = &springs.springs[index];
            let above = match spring.parent {
                Some(parent) => springs.springs[parent].turn,
                None => turned * self.turn_above(skeleton, spring.joint),
            };
            self.joints[spring.joint].rotation = (above.inverse() * spring.turn).normalize();
        }
        self.place(skeleton);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::rope;
    use thrust_core::math::vec3;

    const SOFT: SpringDesc = SpringDesc {
        stiffness: 9.0,
        damping: 0.35,
        gravity: 0.0,
        radius: 0.02,
    };

    fn run(springs: &mut Springs, frames: usize, delta: f32, actor: impl Fn(f32) -> Affine3A) -> Pose {
        let skeleton = rope(6, 0.1);
        let mut pose = Pose::rest(&skeleton);
        for frame in 0..frames {
            pose.reset(&skeleton);
            let actor = actor(frame as f32 * delta);
            pose.sway(&skeleton, springs, &actor, delta);
        }
        pose
    }

    #[test]
    fn a_tail_lags_behind_and_comes_to_rest() {
        let skeleton = rope(6, 0.1);
        let mut springs = Springs::new(&skeleton, &[1], SOFT, Vec::new());
        let moving = |time: f32| Affine3A::from_translation(Vec3::X * time * 3.0);
        let start = |time: f32| moving(time * time * 0.5);
        let behind = run(&mut springs, 20, 1.0 / 60.0, start).at(5);
        assert!(behind.x < -0.02, "{behind}");
        let still = run(&mut springs, 300, 1.0 / 60.0, |_| moving(0.05)).at(5);
        assert!(still.distance(vec3(0.0, 0.5, 0.0)) < 1e-3, "{still}");
    }

    #[test]
    fn a_tail_keeps_its_length_and_stays_out_of_a_ball() {
        let skeleton = rope(6, 0.1);
        let ball = Bumper {
            joint: 0,
            ends: [vec3(0.05, 0.3, 0.0); 2],
            radius: 0.12,
        };
        let mut springs = Springs::new(&skeleton, &[1], SOFT, vec![ball]);
        let pose = run(&mut springs, 240, 1.0 / 60.0, |_| Affine3A::IDENTITY);
        for joint in 1..6 {
            assert!((pose.at(joint).distance(pose.at(joint - 1)) - 0.1).abs() < 1e-4);
        }
        for joint in 2..6 {
            let distance = pose.at(joint).distance(ball.ends[0]);
            assert!(distance > 0.135, "{joint} {distance}");
        }
    }

    #[test]
    fn slow_and_fast_frames_hang_alike() {
        let hanging = SpringDesc { gravity: 9.8, ..SOFT };
        let ends = [1.0 / 30.0, 1.0 / 144.0].map(|delta: f32| {
            let mut springs = Springs::new(&rope(6, 0.1), &[1], hanging, Vec::new());
            let tilted = |_| Affine3A::from_rotation_z(1.2);
            run(&mut springs, (4.0 / delta) as usize, delta, tilted).at(5)
        });
        assert!(ends[0].distance(ends[1]) < 2e-3, "{ends:?}");
        assert!(ends[0].x > 0.02 || ends[0].x < -0.02, "{ends:?}");
    }
}
