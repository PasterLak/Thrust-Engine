use crate::Pose;
use thrust_asset::Skeleton;
use thrust_core::math::{Affine3A, Quat, Vec3};

#[derive(Clone, Copy, Debug)]
struct Pair {
    from: usize,
    to: usize,
    before: Quat,
    after: Quat,
}

#[derive(Clone, Debug)]
pub struct Retarget {
    pairs: Vec<Pair>,
    rest: Vec3,
    size: f32,
    start: Vec3,
    into: Affine3A,
}

impl Retarget {
    pub fn new(from: &Skeleton, to: &Skeleton, pairs: &[(usize, usize)]) -> Option<Self> {
        let mut rests = [Pose::rest(from), Pose::rest(to)];
        rests[0].place(from);
        rests[1].place(to);
        let mut pairs: Vec<_> = pairs
            .iter()
            .map(|(source, target)| Pair {
                from: *source,
                to: *target,
                before: rests[0].turn(from, *source).inverse(),
                after: rests[1].turn(to, *target),
            })
            .collect();
        pairs.sort_by_key(|pair| pair.to);
        let first = pairs.first()?;
        let (rest, start) = (rests[0].at(first.from), rests[1].at(first.to));
        let above = to.joints[first.to].parent;
        let above = above.map_or(Affine3A::IDENTITY, |parent| rests[1].world_of(parent));
        Some(Self {
            rest,
            start,
            size: if rest.y.abs() > 1e-4 {
                start.y / rest.y
            } else {
                1.0
            },
            into: above.inverse(),
            pairs,
        })
    }

    pub fn by_name(from: &Skeleton, to: &Skeleton) -> Option<Self> {
        let plain = |name: &str| name.rsplit(':').next().unwrap_or(name).to_lowercase();
        let find = |name: &str| {
            let name = plain(name);
            let same = |joint: &thrust_asset::Joint| plain(&joint.name) == name;
            (!name.is_empty())
                .then(|| from.joints.iter().position(same))
                .flatten()
        };
        let pairs: Vec<_> = to
            .joints
            .iter()
            .enumerate()
            .filter_map(|(index, joint)| Some((find(&joint.name)?, index)))
            .collect();
        Self::new(from, to, &pairs)
    }

    pub fn apply(&self, from: (&Skeleton, &mut Pose), to: (&Skeleton, &mut Pose)) {
        let ((from, source), (to, pose)) = (from, to);
        source.place(from);
        let place = self.start + (source.at(self.pairs[0].from) - self.rest) * self.size;
        pose.joints[self.pairs[0].to].position = self.into.transform_point3(place);
        for pair in &self.pairs {
            let turn = source.turn(from, pair.from) * pair.before * pair.after;
            let above = pose.turn_above(to, pair.to);
            pose.joints[pair.to].rotation = (above.inverse() * turn).normalize();
        }
        pose.place(to);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::person;

    #[test]
    fn a_pose_moves_to_a_bigger_body_with_other_axes() {
        let small = person();
        let mut big = person();
        let axes = |index: usize| Quat::from_rotation_y(index as f32) * Quat::from_rotation_x(0.7);
        for (index, joint) in big.joints.iter_mut().enumerate() {
            let above = joint.parent.map_or(Quat::IDENTITY, axes);
            joint.rest.position = above.inverse() * joint.rest.position * 2.0;
            joint.rest.rotation = above.inverse() * axes(index);
            joint.name = format!("rig:{}", joint.name.to_uppercase());
        }
        let mut source = Pose::rest(&small);
        for (index, joint) in source.joints.iter_mut().enumerate() {
            joint.rotation = Quat::from_rotation_x((index as f32).sin() * 0.8);
        }
        source.joints[0].position += Vec3::new(0.1, -0.2, 0.3);
        let mut target = Pose::rest(&big);
        let retarget = Retarget::by_name(&small, &big).unwrap();
        retarget.apply((&small, &mut source), (&big, &mut target));
        for joint in 0..small.joints.len() {
            let (want, got) = (source.at(joint) * 2.0, target.at(joint));
            assert!(want.distance(got) < 1e-4, "{joint}: {want} {got}");
        }
    }
}
