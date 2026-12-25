use crate::travel::{Root, Travel};
use crate::{Footage, Pose};
use thrust_asset::Skeleton;
use thrust_core::math::{Quat, Vec2, Vec3, vec2};

const SAMPLES: usize = 64;
const LOW: f32 = 0.25;
const FLAT: f32 = 0.02;
const IN_PLACE: f32 = 0.05;
const STEADY: f32 = 0.35;
const SLACK: f32 = 0.12;
const ROUNDS: usize = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stride {
    pub velocity: Vec2,
    pub length: f32,
    pub start: f32,
    pub planted: [[f32; 2]; 2],
}

struct Traced {
    places: [Vec3; SAMPLES],
    lowest: f32,
    highest: f32,
}

impl Traced {
    fn low(&self, index: usize) -> bool {
        let span = self.highest - self.lowest;
        span < FLAT || self.places[index].y < self.lowest + span * LOW
    }

    fn speed(&self, index: usize, loops: Vec3, step: f32) -> Vec2 {
        let next = (index + 1) % SAMPLES;
        let wrapped = if next == 0 { loops } else { Vec3::ZERO };
        let moved = self.places[next] + wrapped - self.places[index];
        vec2(moved.x, moved.z) / step
    }
}

fn longest(planted: &[bool; SAMPLES]) -> [f32; 2] {
    let Some(gap) = planted.iter().position(|down| !down) else {
        return [0.0, 1.0];
    };
    let (mut best, mut run) = ((0, 0), 0);
    for step in 1..=SAMPLES {
        if planted[(gap + step) % SAMPLES] {
            run += 1;
            if run > best.0 {
                best = (run, gap + step + 1 - run);
            }
        } else {
            run = 0;
        }
    }
    let share = |samples: usize| samples as f32 / SAMPLES as f32;
    [share(best.1 % SAMPLES), share(best.0)]
}

fn allowed(velocity: Vec2) -> f32 {
    velocity.length() * STEADY + SLACK
}

fn carried_by(traces: &[Traced; 2], step: f32) -> Vec2 {
    let mut velocity = Vec2::ZERO;
    for round in 0..ROUNDS {
        let mut sum = (Vec2::ZERO, 0.0f32);
        for trace in traces {
            for index in (0..SAMPLES).filter(|index| trace.low(*index)) {
                let speed = trace.speed(index, Vec3::ZERO, step);
                if round == 0 || (speed + velocity).length() < allowed(velocity) {
                    sum = (sum.0 - speed, sum.1 + 1.0);
                }
            }
        }
        if sum.1 > 0.0 {
            velocity = sum.0 / sum.1;
        }
    }
    velocity
}

impl Stride {
    pub fn measure(skeleton: &Skeleton, clip: &impl Footage, feet: [usize; 2], root: Option<&Root>) -> Self {
        let duration = clip.duration().max(1e-3);
        let step = duration / SAMPLES as f32;
        let whole = root.map_or(Travel::default(), |root| root.between(clip, 0.0, duration));
        let mut pose = Pose::rest(skeleton);
        let mut traces = feet.map(|_| Traced {
            places: [Vec3::ZERO; SAMPLES],
            lowest: f32::MAX,
            highest: f32::MIN,
        });
        for index in 0..SAMPLES {
            let time = index as f32 * step;
            pose.reset(skeleton);
            pose.sample(clip, time);
            let travel = root.map_or(Travel::default(), |root| {
                root.strip(&mut pose);
                root.between(clip, 0.0, time)
            });
            pose.place(skeleton);
            for (trace, joint) in traces.iter_mut().zip(feet) {
                let place = travel.offset + Quat::from_rotation_y(travel.yaw) * pose.at(joint);
                trace.places[index] = place;
                trace.lowest = trace.lowest.min(place.y);
                trace.highest = trace.highest.max(place.y);
            }
        }
        let travels = whole.offset.length() > IN_PLACE;
        let velocity = if travels {
            vec2(whole.offset.x, whole.offset.z) / duration
        } else {
            carried_by(&traces, step)
        };
        let (carried, loops) = if travels {
            (Vec2::ZERO, whole.offset)
        } else {
            (velocity, Vec3::ZERO)
        };
        let planted = traces.map(|trace| {
            let mut down = [false; SAMPLES];
            for (index, down) in down.iter_mut().enumerate() {
                *down = trace.low(index)
                    && (trace.speed(index, loops, step) + carried).length() < allowed(velocity);
            }
            longest(&down)
        });
        let [begin, share] = planted[0];
        Self {
            velocity,
            length: velocity.length() * duration,
            start: if share < 1.0 {
                (begin + share * 0.5).fract()
            } else {
                0.0
            },
            planted,
        }
    }

    pub fn stands(&self, foot: usize, phase: f32) -> bool {
        let [begin, share] = self.planted[foot];
        (phase - begin).rem_euclid(1.0) < share
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::person;
    use crate::{Grip, Limb, Motion, Player, State, joint_named};
    use thrust_asset::{Channel, Clip, Interpolation, Track};
    use thrust_core::math::{Affine3A, vec3};

    const KEYS: usize = 48;
    const FRAME: f32 = 1.0 / 60.0;

    fn walk(velocity: Vec2, duration: f32, stance: f32, begin: f32, rooted: bool) -> Clip {
        let skeleton = person();
        let feet = ["ankle", "other_ankle"].map(|name| joint_named(&skeleton, name).unwrap());
        let legs = feet.map(|foot| Limb::new(&skeleton, foot, Vec3::Z).unwrap());
        let reach = velocity * duration * stance;
        let poses: Vec<Pose> = (0..=KEYS)
            .map(|key| {
                let share = key as f32 / KEYS as f32;
                let mut pose = Pose::rest(&skeleton);
                pose.joints[0].position.y = 0.82;
                for (side, leg) in legs.iter().enumerate() {
                    let phase = (share + begin + side as f32 * 0.5).fract();
                    let (along, lift) = if phase < stance {
                        (0.5 - phase / stance, 0.0)
                    } else {
                        let part = (phase - stance) / (1.0 - stance);
                        (part - 0.5, (part * std::f32::consts::PI).sin() * 0.15)
                    };
                    let place = reach * along;
                    let across = if side == 0 { 0.1 } else { -0.1 };
                    let goal = crate::Goal::at(vec3(across + place.x, 0.1 + lift, place.y));
                    pose.reach(&skeleton, leg, &goal);
                }
                if rooted {
                    let gone = velocity * duration * share;
                    pose.joints[0].position += vec3(gone.x, 0.0, gone.y);
                }
                pose
            })
            .collect();
        let track = |joint, channel| Track {
            joint,
            times: (0..=KEYS)
                .map(|key| key as f32 / KEYS as f32 * duration)
                .collect(),
            interpolation: Interpolation::Linear,
            channel,
        };
        let mut tracks: Vec<_> = (0..skeleton.joints.len())
            .map(|joint| {
                let turns = poses.iter().map(|pose| pose.joints[joint].rotation);
                track(joint, Channel::Rotation(turns.collect()))
            })
            .collect();
        let places = poses.iter().map(|pose| pose.joints[0].position).collect();
        tracks.push(track(0, Channel::Position(places)));
        Clip {
            name: String::new(),
            duration,
            tracks,
        }
    }

    #[test]
    fn speed_and_steps_come_from_the_clip_with_and_without_travel() {
        let skeleton = person();
        let feet = [3, 6];
        let root = Root::new(&skeleton, 0);
        for velocity in [vec2(0.0, 1.2), vec2(0.7, 0.0), vec2(-0.5, -0.5)] {
            for rooted in [false, true] {
                let clip = walk(velocity, 0.9, 0.55, 0.3, rooted);
                let stride = Stride::measure(&skeleton, &clip, feet, rooted.then_some(&root));
                assert!(stride.velocity.distance(velocity) < 0.06, "{stride:?}");
                let middle: f32 = 0.55 * 0.5 - 0.3 + 1.0;
                assert!((stride.start - middle.fract()).abs() < 0.04, "{stride:?}");
                let shares = stride.planted.map(|planted| planted[1]);
                assert!(
                    shares.iter().all(|share| (share - 0.55).abs() < 0.08),
                    "{shares:?}"
                );
            }
        }
    }

    #[test]
    fn mixed_directions_move_as_fast_as_asked_and_feet_hold() {
        let skeleton = person();
        let feet = [3, 6];
        let legs = feet.map(|foot| Limb::new(&skeleton, foot, Vec3::Z).unwrap());
        let clips = [
            walk(Vec2::ZERO, 1.0, 0.9, 0.0, true),
            walk(vec2(0.0, 1.3), 0.8, 0.6, 0.0, true),
            walk(vec2(0.0, 2.2), 0.7, 0.4, 0.2, true),
            walk(vec2(0.8, 0.0), 0.8, 0.6, 0.4, true),
            walk(vec2(-0.8, 0.0), 0.8, 0.6, 0.7, true),
        ];
        let state = State {
            motion: Motion::Gaits(vec![0, 1, 2, 3, 4]),
            speed: 1.0,
            looped: true,
        };
        let mut player = Player::new(&skeleton, vec![state], Vec::new(), Some(0));
        player.measure(&skeleton, &clips, feet);
        for wish in [vec2(0.0, 1.3), vec2(0.0, 1.8), vec2(0.4, 0.8), vec2(-0.6, 0.3)] {
            player.aim(wish);
            let mut grip = Grip::new(legs, feet);
            let mut pose = Pose::rest(&skeleton);
            let mut actor = Affine3A::IDENTITY;
            let (mut before, mut down) = ([Vec3::ZERO; 2], [0.0; 2]);
            let (mut slid, mut stood) = (0.0, 0.0f32);
            for frame in 0..240 {
                let step = player.advance(&skeleton, &clips, FRAME, &mut pose, |_| {});
                actor.translation += thrust_core::math::Vec3A::from(step.offset);
                let planted = player.planted();
                pose.grip(&skeleton, &mut grip, &actor, planted, FRAME);
                for foot in 0..2 {
                    let place = actor.transform_point3(pose.at(feet[foot]));
                    if frame > 60 && planted[foot] >= 0.5 && down[foot] >= 0.5 {
                        slid += ((place - before[foot]) * vec3(1.0, 0.0, 1.0)).length();
                        stood += FRAME;
                    }
                    before[foot] = place;
                }
                down = planted;
            }
            let moved = vec2(actor.translation.x, actor.translation.z) / 4.0;
            assert!(
                moved.distance(wish) < 0.15 * wish.length(),
                "{wish} became {moved}"
            );
            assert!(slid / stood < 0.02 * wish.length(), "{wish}: {}", slid / stood);
        }
    }
}
