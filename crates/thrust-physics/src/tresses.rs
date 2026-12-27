use thrust_core::math::{Affine3A, Quat, Vec3};

const STEP: f32 = 1.0 / 120.0;
const MOST_STEPS: u32 = 6;
const PINNED: usize = 2;
const LEAP: f32 = 1.5;

#[derive(Clone, Copy, Debug)]
pub struct Bead {
    pub ends: [Vec3; 2],
    pub radius: f32,
}

#[derive(Clone, Debug)]
pub struct TressDesc {
    pub joints: usize,
    pub points: Vec<Vec3>,
    pub beads: Vec<Bead>,
    pub stiffness: [f32; 2],
    pub drag: f32,
    pub gravity: f32,
}

pub struct Tresses {
    desc: TressDesc,
    lengths: Vec<f32>,
    spare: Vec<f32>,
    now: Vec<Vec3>,
    before: Vec<Vec3>,
    root: Affine3A,
    owed: f32,
    fresh: bool,
}

impl Bead {
    fn gap(&self, point: Vec3) -> (Vec3, f32) {
        let [a, b] = self.ends;
        let along = b - a;
        let share = ((point - a).dot(along) / along.length_squared().max(1e-12)).clamp(0.0, 1.0);
        let away = point - (a + along * share);
        let far = away.length();
        (away / far.max(1e-6), far)
    }
}

impl Tresses {
    pub fn new(desc: TressDesc) -> Self {
        let joints = desc.joints.max(PINNED + 1);
        let whole = desc.points.len() / joints * joints;
        let desc = TressDesc {
            joints,
            points: desc.points[..whole].to_vec(),
            ..desc
        };
        let points = &desc.points;
        let lengths = (0..whole)
            .map(|index| {
                if index % joints == 0 {
                    0.0
                } else {
                    points[index].distance(points[index - 1])
                }
            })
            .collect();
        let spare = points
            .iter()
            .flat_map(|point| desc.beads.iter().map(|bead| bead.gap(*point).1.min(bead.radius)))
            .collect();
        Self {
            now: points.clone(),
            before: points.clone(),
            lengths,
            spare,
            desc,
            root: Affine3A::IDENTITY,
            owed: 0.0,
            fresh: true,
        }
    }

    pub fn bones(&self) -> usize {
        self.desc.points.len()
    }

    pub fn positions(&self) -> &[Vec3] {
        &self.now
    }

    pub fn advance(&mut self, delta: f32, root: Affine3A, wind: impl Fn(Vec3) -> Vec3) {
        let far = (Vec3::from(root.translation) - Vec3::from(self.root.translation)).length();
        if self.fresh || far > LEAP {
            for (index, point) in self.desc.points.iter().enumerate() {
                self.now[index] = root.transform_point3(*point);
            }
            self.before.copy_from_slice(&self.now);
            (self.root, self.fresh, self.owed) = (root, false, 0.0);
            return;
        }
        self.owed += delta.max(0.0);
        let steps = ((self.owed / STEP) as u32).min(MOST_STEPS);
        if steps == 0 {
            return;
        }
        self.owed = (self.owed - steps as f32 * STEP).min(STEP);
        let (_, turn, place) = root.to_scale_rotation_translation();
        let (_, old_turn, old_place) = self.root.to_scale_rotation_translation();
        for step in 1..=steps {
            let share = step as f32 / steps as f32;
            let frame = Affine3A::from_rotation_translation(
                old_turn.slerp(turn, share),
                old_place.lerp(place, share),
            );
            self.step(frame, &wind);
        }
        self.root = root;
    }

    fn step(&mut self, root: Affine3A, wind: &impl Fn(Vec3) -> Vec3) {
        let joints = self.desc.joints;
        let down = Vec3::NEG_Y * self.desc.gravity;
        let fall = (down - root.transform_vector3(down)) * (STEP * STEP);
        let inward = root.inverse();
        let kept = (-self.desc.drag * STEP).exp();
        let beads = self.desc.beads.len();
        for index in 0..self.now.len() {
            let joint = index % joints;
            let goal = root.transform_point3(self.desc.points[index]);
            if joint < PINNED {
                self.before[index] = goal;
                self.now[index] = goal;
                continue;
            }
            let along = joint as f32 / (joints - 1) as f32;
            let [stiff, loose] = self.desc.stiffness;
            let hold = 1.0 - (-(stiff * (loose / stiff).powf(along.sqrt())) * STEP).exp();
            let old = self.now[index];
            let moved = (old - self.before[index]) * kept;
            let blown = wind(old) * (along * STEP * STEP);
            let mut point = old + moved + fall + blown;
            point += (goal - point) * hold;
            let anchor = self.now[index - 1];
            let away = (point - anchor).normalize_or(goal - anchor);
            point = anchor + away * self.lengths[index];
            let mut local = inward.transform_point3(point);
            for (bead, spare) in self.desc.beads.iter().zip(&self.spare[index * beads..]) {
                let (out, far) = bead.gap(local);
                if far < *spare {
                    local += out * (spare - far);
                }
            }
            point = root.transform_point3(local);
            self.before[index] = old;
            self.now[index] = point;
        }
    }

    pub fn pose(&self, output: &mut [Affine3A]) {
        let joints = self.desc.joints;
        let inward = self.root.inverse();
        for (index, bone) in output.iter_mut().enumerate().take(self.now.len()) {
            let ahead = if index % joints + 1 < joints {
                index
            } else {
                index - 1
            };
            let rest = self.desc.points[ahead + 1] - self.desc.points[ahead];
            let here = inward.transform_vector3(self.now[ahead + 1] - self.now[ahead]);
            let turn = Quat::from_rotation_arc(rest.normalize_or(Vec3::Y), here.normalize_or(Vec3::Y));
            let place = inward.transform_point3(self.now[index]);
            *bone = Affine3A::from_rotation_translation(turn, place - turn * self.desc.points[index]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use thrust_core::math::vec3;

    fn tresses(beads: Vec<Bead>) -> Tresses {
        Tresses::new(TressDesc {
            joints: 8,
            points: (0..16)
                .map(|index| vec3((index / 8) as f32 * 0.2, (index % 8) as f32 * -0.1, 0.0))
                .collect(),
            beads,
            stiffness: [60.0, 2.0],
            drag: 2.0,
            gravity: 9.8,
        })
    }

    fn calm(_: Vec3) -> Vec3 {
        Vec3::ZERO
    }

    #[test]
    fn hair_rests_in_its_shape_and_returns_to_it() {
        let mut hair = tresses(Vec::new());
        let rest = hair.positions().to_vec();
        for _ in 0..60 {
            hair.advance(1.0 / 60.0, Affine3A::IDENTITY, calm);
        }
        let still = hair
            .positions()
            .iter()
            .zip(&rest)
            .map(|(a, b)| a.distance(*b))
            .fold(0.0, f32::max);
        assert!(still < 1e-4, "{still}");
        for _ in 0..60 {
            hair.advance(1.0 / 60.0, Affine3A::IDENTITY, |_| Vec3::X * 30.0);
        }
        assert!(hair.positions()[7].x > 0.05);
        for _ in 0..600 {
            hair.advance(1.0 / 60.0, Affine3A::IDENTITY, calm);
        }
        let back = hair
            .positions()
            .iter()
            .zip(&rest)
            .map(|(a, b)| a.distance(*b))
            .fold(0.0, f32::max);
        assert!(back < 0.01, "{back}");
    }

    #[test]
    fn tips_lag_behind_a_turning_head_and_keep_their_length() {
        let mut hair = tresses(Vec::new());
        hair.advance(1.0 / 60.0, Affine3A::IDENTITY, calm);
        for frame in 1..=6 {
            let root = Affine3A::from_translation(Vec3::X * frame as f32 * 0.05);
            hair.advance(1.0 / 60.0, root, calm);
        }
        let points = hair.positions();
        assert!(points[7].x < points[0].x - 0.05);
        for joint in 1..8 {
            assert!((points[joint].distance(points[joint - 1]) - 0.1).abs() < 0.005);
        }
    }

    #[test]
    fn hair_stays_out_of_beads_and_poses_match_the_points() {
        let bead = Bead {
            ends: [vec3(0.25, -0.6, -0.5), vec3(0.25, -0.6, 0.5)],
            radius: 0.15,
        };
        let mut hair = tresses(vec![bead]);
        for _ in 0..120 {
            hair.advance(1.0 / 60.0, Affine3A::IDENTITY, |_| Vec3::X * 60.0);
        }
        for point in &hair.positions()[..8] {
            assert!(bead.gap(*point).1 > 0.149);
        }
        let mut bones = [Affine3A::IDENTITY; 16];
        hair.pose(&mut bones);
        for ((bone, rest), now) in bones.iter().zip(&hair.desc.points).zip(hair.positions()) {
            assert!(bone.transform_point3(*rest).distance(*now) < 1e-4);
        }
    }
}
