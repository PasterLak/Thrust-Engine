use crate::Pose;
use thrust_asset::Skeleton;
use thrust_core::math::{Mat3, Quat, Vec3};

const SOFT: f32 = 0.04;

#[derive(Clone, Copy, Debug)]
pub struct Goal {
    pub position: Vec3,
    pub turn: Option<Quat>,
    pub bend: Option<Vec3>,
    pub weight: f32,
}

impl Goal {
    pub fn at(position: Vec3) -> Self {
        Self {
            position,
            turn: None,
            bend: None,
            weight: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Limb {
    joints: [usize; 3],
    bend: Vec3,
}

fn beside(direction: Vec3, along: Vec3) -> Vec3 {
    let across = direction - along * direction.dot(along);
    across
        .try_normalize()
        .unwrap_or_else(|| along.any_orthonormal_vector())
}

fn frame(along: Vec3, bend: Vec3) -> Quat {
    let side = beside(bend, along);
    Quat::from_mat3(&Mat3::from_cols(along, side, along.cross(side)))
}

impl Limb {
    pub fn new(skeleton: &Skeleton, end: usize, bend: Vec3) -> Option<Self> {
        let middle = skeleton.joints.get(end)?.parent?;
        let start = skeleton.joints[middle].parent?;
        let turn = Pose::rest(skeleton).turn(skeleton, start);
        Some(Self {
            joints: [start, middle, end],
            bend: turn.inverse() * bend,
        })
    }

    pub fn joints(&self) -> [usize; 3] {
        self.joints
    }
}

impl Pose {
    pub fn reach(&mut self, skeleton: &Skeleton, limb: &Limb, goal: &Goal) {
        if goal.weight <= 0.0 {
            return;
        }
        self.place(skeleton);
        let [start, middle, end] = limb.joints;
        let places = limb.joints.map(|joint| self.at(joint));
        let (upper, lower) = (places[1] - places[0], places[2] - places[1]);
        let (above, below) = (upper.length(), lower.length());
        let wanted = places[2].lerp(goal.position, goal.weight) - places[0];
        let (whole, length) = (above + below, wanted.length());
        if above < 1e-5 || below < 1e-5 || length < 1e-5 {
            return;
        }
        let end_turn = self.turn(skeleton, end);
        let soft = whole * SOFT;
        let slack = whole - soft;
        let now = places[2].distance(places[0]);
        let eased = if length > slack {
            whole - soft * (-(length - slack) / soft).exp()
        } else {
            length
        };
        let length_used = eased
            .max(length.min(now))
            .clamp((above - below).abs() + 1e-4, whole);
        let direction = wanted / length;
        let start_turn = self.turn(skeleton, start);
        let along = upper / above;
        let bend = beside(start_turn * limb.bend, along);
        let side = match goal.bend {
            Some(wish) => {
                let own = beside(Quat::from_rotation_arc(along, direction) * bend, direction);
                beside(own.lerp(beside(wish, direction), goal.weight), direction)
            }
            None => beside(Quat::from_rotation_arc(along, direction) * bend, direction),
        };
        let cosine = (above * above + length_used * length_used - below * below)
            / (2.0 * above * length_used).max(1e-6);
        let cosine = cosine.clamp(-1.0, 1.0);
        let sine = (1.0 - cosine * cosine).sqrt();
        let new_along = direction * cosine + side * sine;
        let new_bend = side * cosine - direction * sine;
        let turned = frame(new_along, new_bend) * frame(along, bend).inverse();
        self.set_turn(skeleton, start, turned * start_turn);
        let (knee, foot) = (self.at(middle), self.at(end));
        let goal_place = places[0] + direction * length_used;
        let arc = Quat::from_rotation_arc((foot - knee) / below, (goal_place - knee).normalize_or_zero());
        let middle_turn = self.turn(skeleton, middle);
        self.set_turn(skeleton, middle, arc * middle_turn);
        let turn = goal
            .turn
            .map_or(end_turn, |turn| end_turn.slerp(turn, goal.weight));
        self.set_turn(skeleton, end, turn);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::joint_named;
    use crate::testing::person;
    use thrust_core::math::vec3;

    fn leg(skeleton: &Skeleton) -> Limb {
        Limb::new(skeleton, joint_named(skeleton, "ankle").unwrap(), Vec3::Z).unwrap()
    }

    #[test]
    fn a_leg_reaches_every_near_place_with_its_knee_forward() {
        let skeleton = person();
        let limb = leg(&skeleton);
        for step in 0..200 {
            let turn = step as f32 * 0.7;
            let place = vec3(
                0.1 + 0.25 * turn.sin(),
                0.35 + 0.2 * (turn * 0.37).cos(),
                0.25 * turn.cos(),
            );
            let mut pose = Pose::rest(&skeleton);
            pose.reach(&skeleton, &limb, &Goal::at(place));
            let [hip, knee, ankle] = limb.joints().map(|joint| pose.at(joint));
            assert!(ankle.distance(place) < 1e-3, "{place} {ankle}");
            assert!((hip.distance(knee) - 0.4).abs() < 1e-4);
            assert!(knee.z > hip.lerp(ankle, 0.5).z, "{place} {knee}");
            let turn = pose.turn(&skeleton, limb.joints()[2]);
            assert!(turn.angle_between(Quat::IDENTITY) < 2e-3);
        }
    }

    #[test]
    fn the_knee_points_where_it_is_told() {
        let skeleton = person();
        let limb = leg(&skeleton);
        let mut pose = Pose::rest(&skeleton);
        let goal = Goal {
            bend: Some(vec3(1.0, 0.0, 1.0)),
            ..Goal::at(vec3(0.1, 0.4, 0.0))
        };
        pose.reach(&skeleton, &limb, &goal);
        let knee = pose.at(limb.joints()[1]) - vec3(0.1, 0.65, 0.0);
        assert!((knee.x - knee.z).abs() < 1e-3 && knee.x > 0.1, "{knee}");
        assert!(pose.at(limb.joints()[2]).distance(goal.position) < 1e-3);
    }

    #[test]
    fn a_far_goal_straightens_the_leg_without_a_jump() {
        let skeleton = person();
        let limb = leg(&skeleton);
        let mut last: Option<f32> = None;
        for step in 0..200 {
            let mut pose = Pose::rest(&skeleton);
            pose.reach(&skeleton, &limb, &Goal::at(vec3(0.1, 0.4, 0.0)));
            let far = 0.6 + step as f32 * 0.002;
            pose.reach(&skeleton, &limb, &Goal::at(vec3(0.1, 0.9 - far, 0.0)));
            let knee = pose.at(limb.joints()[1]).z;
            assert!(knee > 0.0);
            assert!(
                last.is_none_or(|last| last - knee < 0.004 && last > knee),
                "{far}"
            );
            last = Some(knee);
        }
    }

    #[test]
    fn half_a_weight_goes_half_the_way() {
        let skeleton = person();
        let limb = leg(&skeleton);
        let mut pose = Pose::rest(&skeleton);
        let goal = Goal {
            weight: 0.5,
            ..Goal::at(vec3(0.1, 0.5, 0.2))
        };
        pose.reach(&skeleton, &limb, &goal);
        let place = pose.at(limb.joints()[2]);
        assert!(place.distance(vec3(0.1, 0.3, 0.1)) < 1e-3, "{place}");
    }
}
