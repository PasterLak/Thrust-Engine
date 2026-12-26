use crate::fur::Fur;
use crate::mesh::Mesh;
use crate::rig::Influence;
use thrust_core::math::Vec3;
use thrust_core::{Error, Result};

const LOOKS: usize = 5;
const TRIED: usize = 4096;
const FULL: f32 = 65535.0;
const MOST_BONES: usize = 1 << 16;

type Look = [Vec3; LOOKS];

#[derive(Clone, Debug, Default)]
pub struct Locks {
    pub points: usize,
    pub lines: Vec<Vec3>,
    pub spread: Vec<f32>,
}

struct Strands<'a> {
    mesh: &'a Mesh,
    joints: usize,
}

impl Strands<'_> {
    fn corners(&self) -> usize {
        self.joints * 2 + 1
    }

    fn count(&self) -> usize {
        self.mesh.vertices.len() / self.corners()
    }

    fn joint(&self, strand: usize, joint: usize) -> Vec3 {
        let first = strand * self.corners() + joint * 2;
        let at = |corner: usize| Vec3::from(self.mesh.vertices[corner].position);
        if joint == self.joints {
            at(first)
        } else {
            (at(first) + at(first + 1)) * 0.5
        }
    }

    fn at(&self, strand: usize, along: f32) -> Vec3 {
        let far = along * self.joints as f32;
        let joint = (far as usize).min(self.joints - 1);
        let from = self.joint(strand, joint);
        from.lerp(self.joint(strand, joint + 1), far - joint as f32)
    }

    fn look(&self, strand: usize) -> Look {
        std::array::from_fn(|index| self.at(strand, index as f32 / (LOOKS - 1) as f32))
    }
}

fn apart(a: &Look, b: &Look) -> f32 {
    a.iter().zip(b).map(|(a, b)| a.distance_squared(*b)).sum()
}

fn nearest(looks: &[Look], look: &Look) -> (usize, f32) {
    let away = looks.iter().map(|other| apart(other, look)).enumerate();
    away.min_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0, 0.0))
}

fn spread(looks: &[Look], count: usize) -> Vec<Look> {
    let mut chosen = vec![looks[0]];
    let mut away: Vec<f32> = looks.iter().map(|look| apart(look, &looks[0])).collect();
    while chosen.len() < count.min(looks.len()) {
        let far = (0..looks.len()).max_by(|a, b| away[*a].total_cmp(&away[*b]));
        let next = looks[far.unwrap_or(0)];
        for (away, look) in away.iter_mut().zip(looks) {
            *away = away.min(apart(look, &next));
        }
        chosen.push(next);
    }
    chosen
}

impl Locks {
    pub fn choose(hair: &Mesh, fur: &Fur, count: usize, points: usize) -> Result<Self> {
        let strands = fur.strands_of(hair)?;
        let total = strands.count();
        if total == 0 || count == 0 || points < 2 || count * (points - 1) >= MOST_BONES {
            let text = "hair needs strands, a lock, two points and fewer than 65536 bones";
            return Err(Error::new("asset.locks", text));
        }
        let tried = total.min(TRIED);
        let picks: Vec<usize> = (0..tried).map(|index| index * total / tried).collect();
        let looks: Vec<Look> = picks.iter().map(|strand| strands.look(*strand)).collect();
        let chosen = spread(&looks, count);
        let homes: Vec<usize> = looks.iter().map(|look| nearest(&chosen, look).0).collect();
        let mut sums = vec![([Vec3::ZERO; LOOKS], 0.0_f32); chosen.len()];
        for (look, home) in looks.iter().zip(&homes) {
            let (sum, members) = &mut sums[*home];
            sum.iter_mut().zip(look).for_each(|(sum, place)| *sum += *place);
            *members += 1.0;
        }
        let mut lines = Vec::with_capacity(chosen.len() * points);
        let mut spread = Vec::with_capacity(chosen.len() * points);
        for (home, (sum, members)) in sums.iter().enumerate().filter(|(_, sum)| sum.1 > 0.0) {
            let middle = sum.map(|place| place / *members);
            let strand = picks[nearest(&looks, &middle).0];
            for point in 0..points {
                let along = point as f32 / (points - 1) as f32;
                let line = strands.at(strand, along);
                let own = picks.iter().zip(&homes).filter(|(_, other)| **other == home);
                let far = own.map(|(other, _)| strands.at(*other, along).distance_squared(line));
                lines.push(line);
                spread.push((far.sum::<f32>() / members).sqrt());
            }
        }
        Ok(Self {
            points,
            lines,
            spread,
        })
    }

    pub fn count(&self) -> usize {
        self.lines.len() / self.points.max(1)
    }

    pub fn bones(&self) -> usize {
        1 + self.count() * (self.points - 1)
    }

    pub fn bind(&self, hair: &Mesh, fur: &Fur) -> Result<Vec<Influence>> {
        let strands = fur.strands_of(hair)?;
        let pieces = self.points - 1;
        let looks: Vec<Look> = self
            .lines
            .chunks_exact(self.points)
            .map(|line| {
                std::array::from_fn(|index| {
                    let far = index as f32 / (LOOKS - 1) as f32 * pieces as f32;
                    let piece = (far as usize).min(pieces - 1);
                    line[piece].lerp(line[piece + 1], far - piece as f32)
                })
            })
            .collect();
        let mut influences = Vec::with_capacity(hair.vertices.len());
        for strand in 0..strands.count() {
            let look = strands.look(strand);
            let mut near = [(0, f32::MAX); 2];
            for (lock, other) in looks.iter().enumerate() {
                let away = apart(other, &look);
                if away < near[0].1 {
                    near = [(lock, away), near[0]];
                } else if away < near[1].1 {
                    near[1] = (lock, away);
                }
            }
            let [first, second] = near.map(|(_, away)| 1.0 / away.max(1e-9));
            let share = second / (first + second);
            for corner in 0..strands.corners() {
                let along = (corner / 2) as f32 / strands.joints as f32;
                influences.push(self.influence([near[0].0, near[1].0], share, along));
            }
        }
        Ok(influences)
    }

    fn influence(&self, locks: [usize; 2], share: f32, along: f32) -> Influence {
        let pieces = self.points - 1;
        let far = along * pieces as f32;
        let piece = (far as usize).min(pieces - 1);
        let later = far - piece as f32;
        let bone = |lock: usize| 1 + lock * pieces + piece;
        let above = |lock: usize| if piece == 0 { 0 } else { bone(lock) - 1 };
        let [first, second] = locks;
        let shares = [
            (1.0 - share) * (1.0 - later),
            (1.0 - share) * later,
            share * (1.0 - later),
        ];
        let mut weights = [0; 4];
        for (weight, share) in weights.iter_mut().zip(shares) {
            *weight = (share * FULL).round() as u16;
        }
        let given: u32 = weights.iter().map(|weight| u32::from(*weight)).sum();
        weights[3] = u32::from(u16::MAX).saturating_sub(given) as u16;
        Influence {
            binds: [above(first), bone(first), above(second), bone(second)].map(|bone| bone as u16),
            weights,
        }
    }
}

impl Fur {
    fn strands_of<'a>(&self, hair: &'a Mesh) -> Result<Strands<'a>> {
        let joints = self.joint_count();
        let strands = Strands { mesh: hair, joints };
        if !hair.vertices.len().is_multiple_of(strands.corners()) {
            let text = "the mesh was not grown by this fur";
            return Err(Error::new("asset.locks", text));
        }
        Ok(strands)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn coat() -> (Fur, Mesh) {
        let mut skin = Mesh::default();
        skin.quad(
            [[0.0, 0.0, 0.0], [0.0, 0.0, 0.1], [0.1, 0.0, 0.1], [0.1, 0.0, 0.0]],
            [[0.0; 2]; 4],
            [0.0, 1.0, 0.0],
        );
        let fur = Fur {
            density: 100_000.0,
            length: [0.05, 0.05],
            joints: 6,
            comb: [0.0; 3],
            ..Fur::default()
        };
        let hair = fur.grow(&skin, |_| 1.0);
        (fur, hair)
    }

    #[test]
    fn locks_lie_apart_and_every_strand_follows_two() -> Result<()> {
        let (fur, hair) = coat();
        let locks = Locks::choose(&hair, &fur, 16, 5)?;
        assert_eq!((locks.count(), locks.bones()), (16, 65));
        let roots: Vec<Vec3> = locks.lines.iter().step_by(5).copied().collect();
        for (index, root) in roots.iter().enumerate() {
            let others = roots[index + 1..].iter();
            assert!(others.map(|other| other.distance(*root)).fold(1.0, f32::min) > 0.005);
        }
        let influences = locks.bind(&hair, &fur)?;
        assert_eq!(influences.len(), hair.vertices.len());
        for (influence, vertex) in influences.iter().zip(&hair.vertices) {
            let sum: u32 = influence.weights.iter().map(|weight| u32::from(*weight)).sum();
            assert!(sum.abs_diff(65535) <= 1, "{sum}");
            if vertex.uv[0] == 0.0 {
                let held = influence.binds.iter().zip(influence.weights);
                assert!(held.filter(|(_, weight)| *weight > 1).all(|(bone, _)| *bone == 0));
            }
        }
        Ok(())
    }

    #[test]
    fn foreign_meshes_are_refused() {
        let (fur, mut hair) = coat();
        hair.vertices.pop();
        assert!(Locks::choose(&hair, &fur, 16, 5).is_err());
        assert!(Locks::choose(&Mesh::default(), &fur, 16, 5).is_err());
    }
}
