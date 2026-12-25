use crate::{Goal, Limb, Pose};
use thrust_asset::Skeleton;
use thrust_core::math::{Quat, Vec3};

const LIFTED: f32 = 0.15;
const SETTLE: f32 = 14.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ground {
    pub height: f32,
    pub normal: Vec3,
}

impl Ground {
    pub const LEVEL: Self = Self {
        height: 0.0,
        normal: Vec3::Y,
    };
}

#[derive(Clone, Copy, Debug)]
struct Foot {
    limb: Limb,
    sole: f32,
    ground: Ground,
}

#[derive(Clone, Debug)]
pub struct Stance {
    hips: usize,
    feet: Vec<Foot>,
    drop: f32,
    fresh: bool,
    pub highest_step: f32,
}

impl Stance {
    pub fn new(skeleton: &Skeleton, hips: usize, legs: &[Limb]) -> Self {
        let mut rest = Pose::rest(skeleton);
        rest.place(skeleton);
        let feet = legs.iter().map(|limb| Foot {
            limb: *limb,
            sole: rest.at(limb.joints()[2]).y,
            ground: Ground::LEVEL,
        });
        Self {
            hips,
            feet: feet.collect(),
            drop: 0.0,
            fresh: true,
            highest_step: 0.45,
        }
    }

    pub fn reset(&mut self) {
        self.fresh = true;
    }
}

impl Pose {
    pub fn stand(
        &mut self,
        skeleton: &Skeleton,
        stance: &mut Stance,
        delta: f32,
        mut ground: impl FnMut(Vec3) -> Option<Ground>,
    ) {
        self.place(skeleton);
        let step = if stance.fresh {
            1.0
        } else {
            1.0 - (-delta * SETTLE).exp()
        };
        stance.fresh = false;
        let (mut lowest, highest) = (0.0f32, stance.highest_step);
        for foot in &mut stance.feet {
            let found = ground(self.at(foot.limb.joints()[2]));
            let found = found.filter(|ground| ground.height.abs() <= highest);
            let found = found.unwrap_or(Ground::LEVEL);
            foot.ground.height += (found.height - foot.ground.height) * step;
            let normal = foot.ground.normal.lerp(found.normal, step);
            foot.ground.normal = normal.normalize_or(Vec3::Y);
            lowest = lowest.min(foot.ground.height);
        }
        stance.drop += (lowest - stance.drop) * step;
        let ankles = |pose: &Self, foot: &Foot| {
            let end = foot.limb.joints()[2];
            (pose.at(end), pose.turn(skeleton, end))
        };
        let above = skeleton.joints[stance.hips].parent;
        let lowered = Vec3::Y * stance.drop;
        for foot in &stance.feet {
            let (place, turn) = ankles(self, foot);
            let planted = 1.0 - ((place.y - foot.sole) / LIFTED).clamp(0.0, 1.0);
            let normal = Vec3::Y.lerp(foot.ground.normal, planted).normalize_or(Vec3::Y);
            let tilt = foot.sole * (1.0 / normal.y.max(0.5) - 1.0);
            let goal = Goal {
                turn: Some(Quat::from_rotation_arc(Vec3::Y, normal) * turn),
                ..Goal::at(place + Vec3::Y * (foot.ground.height + tilt) - lowered)
            };
            self.reach(skeleton, &foot.limb, &goal);
        }
        let above = above.map_or(Vec3::Y, |parent| {
            self.world_of(parent).inverse().transform_vector3(Vec3::Y)
        });
        self.joints[stance.hips].position += above * stance.drop;
        self.place(skeleton);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::joint_named;
    use crate::testing::person;

    fn standing(ground: impl Fn(Vec3) -> Ground, frames: usize) -> [Vec3; 3] {
        let skeleton = person();
        let joint = |name| joint_named(&skeleton, name).unwrap();
        let legs = ["ankle", "other_ankle"];
        let legs = legs.map(|name| Limb::new(&skeleton, joint(name), Vec3::Z).unwrap());
        let mut stance = Stance::new(&skeleton, joint("hips"), &legs);
        let mut pose = Pose::rest(&skeleton);
        for _ in 0..frames {
            pose.reset(&skeleton);
            pose.stand(&skeleton, &mut stance, 1.0 / 60.0, |place| Some(ground(place)));
        }
        ["hips", "ankle", "other_ankle"].map(|name| pose.at(joint(name)))
    }

    #[test]
    fn feet_stand_on_stairs_and_the_hips_follow_the_lower_one() {
        let stairs = |place: Vec3| Ground {
            height: if place.x > 0.0 { 0.2 } else { -0.15 },
            normal: Vec3::Y,
        };
        let [hips, right, left] = standing(stairs, 3);
        assert!((right.y - 0.3).abs() < 0.005, "{right}");
        assert!((left.y + 0.05).abs() < 0.03, "{left}");
        assert!((hips.y - 0.85).abs() < 1e-3, "{hips}");
    }

    #[test]
    fn level_ground_changes_little_and_a_cliff_is_ignored() {
        for height in [0.0, -3.0] {
            let [hips, right, _] = standing(
                |_| Ground {
                    height,
                    normal: Vec3::Y,
                },
                2,
            );
            assert!(hips.distance(Vec3::Y) < 1e-4);
            assert!(right.y < 0.13, "{right}");
        }
    }
}
