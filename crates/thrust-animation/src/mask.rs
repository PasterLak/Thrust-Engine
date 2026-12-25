use thrust_asset::Skeleton;

pub fn joint_named(skeleton: &Skeleton, name: &str) -> Option<usize> {
    let plain = |full: &str| full == name || full.rsplit(':').next() == Some(name);
    skeleton.joints.iter().position(|joint| plain(&joint.name))
}

#[derive(Clone, Debug)]
pub struct Mask {
    shares: Vec<f32>,
}

impl Mask {
    pub fn whole(skeleton: &Skeleton) -> Self {
        Self {
            shares: vec![1.0; skeleton.joints.len()],
        }
    }

    pub fn below(skeleton: &Skeleton, root: usize, soft: usize) -> Self {
        let mut depths = vec![None; skeleton.joints.len()];
        for (index, joint) in skeleton.joints.iter().enumerate() {
            depths[index] = if index == root {
                Some(1)
            } else {
                joint
                    .parent
                    .and_then(|parent| depths[parent])
                    .map(|depth: usize| depth + 1)
            };
        }
        let share = |depth: usize| (depth as f32 / (soft + 1) as f32).min(1.0);
        Self {
            shares: depths.into_iter().map(|depth| depth.map_or(0.0, share)).collect(),
        }
    }

    pub fn inverted(mut self) -> Self {
        self.shares.iter_mut().for_each(|share| *share = 1.0 - *share);
        self
    }

    pub fn shares(&self) -> &[f32] {
        &self.shares
    }

    pub fn shares_mut(&mut self) -> &mut [f32] {
        &mut self.shares
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Pose;
    use crate::testing::person;
    use thrust_core::math::Quat;

    #[test]
    fn a_mask_grows_from_its_root() {
        let skeleton = person();
        let spine = joint_named(&skeleton, "spine").unwrap();
        let mask = Mask::below(&skeleton, spine, 1);
        let share = |name: &str| mask.shares()[joint_named(&skeleton, name).unwrap()];
        assert_eq!([share("hips"), share("spine"), share("head")], [0.0, 0.5, 1.0]);
        assert_eq!([share("knee"), share("hand")], [0.0, 1.0]);
    }

    #[test]
    fn layers_change_only_their_own_joints() {
        let skeleton = person();
        let spine = joint_named(&skeleton, "spine").unwrap();
        let mask = Mask::below(&skeleton, spine, 0);
        let rest = Pose::rest(&skeleton);
        let mut wave = rest.clone();
        let turn = Quat::from_rotation_z(0.6);
        wave.joints.iter_mut().for_each(|joint| joint.rotation = turn);
        let mut pose = rest.clone();
        pose.blend_masked(&wave, &mask, 1.0);
        let mut sum = rest.clone();
        sum.add(&wave, &rest, &mask, 1.0);
        sum.add(&wave, &rest, &mask, 0.5);
        for (index, share) in mask.shares().iter().enumerate() {
            let (want, twice) = (
                turn.to_scaled_axis() * *share,
                turn.to_scaled_axis() * share * 1.5,
            );
            assert!(pose.joints[index].rotation.to_scaled_axis().distance(want) < 1e-5);
            assert!(sum.joints[index].rotation.to_scaled_axis().distance(twice) < 1e-5);
        }
    }
}
