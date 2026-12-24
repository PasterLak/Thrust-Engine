use thrust_core::bytemuck::{Pod, Zeroable};
use thrust_core::math::Vec3;

const BRANCH: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Bounds {
    pub low: Vec3,
    pub high: Vec3,
}

impl Bounds {
    pub fn ball(center: Vec3, radius: f32) -> Self {
        Self {
            low: center - radius,
            high: center + radius,
        }
    }

    pub fn cone(tip: Vec3, reach: f32, direction: Vec3, angle: f32) -> Self {
        let furthest = |along: f32| {
            let gap = (along.clamp(-1.0, 1.0).acos() - angle).max(0.0);
            (gap.cos() * reach).max(0.0) + reach * 1e-3
        };
        Self {
            low: tip - Vec3::from((-direction).to_array().map(furthest)),
            high: tip + Vec3::from(direction.to_array().map(furthest)),
        }
    }

    fn join(self, other: Self) -> Self {
        Self {
            low: self.low.min(other.low),
            high: self.high.max(other.high),
        }
    }
}

#[derive(Clone, Copy, Pod, Zeroable, Debug)]
#[repr(C)]
pub(crate) struct LampNode {
    low: [f32; 3],
    next: u32,
    high: [f32; 3],
    lamp: u32,
}

pub(crate) struct Tree {
    items: Vec<(Bounds, u32)>,
    nodes: Vec<LampNode>,
}

impl Tree {
    pub fn new(capacity: usize) -> Self {
        Self {
            items: Vec::with_capacity(capacity),
            nodes: Vec::with_capacity(capacity * 2),
        }
    }

    pub fn nodes(&self) -> &[LampNode] {
        &self.nodes
    }

    pub fn build(&mut self, bounds: &[Option<Bounds>]) {
        self.items.clear();
        self.nodes.clear();
        let lit = (0..).zip(bounds);
        self.items
            .extend(lit.filter_map(|(index, bounds)| Some(((*bounds)?, index))));
        if !self.items.is_empty() {
            split(&mut self.items, &mut self.nodes);
        }
    }
}

fn split(items: &mut [(Bounds, u32)], nodes: &mut Vec<LampNode>) {
    let whole = items[1..]
        .iter()
        .fold(items[0].0, |whole, (bounds, _)| whole.join(*bounds));
    let place = nodes.len();
    nodes.push(LampNode {
        low: whole.low.to_array(),
        next: place as u32 + 1,
        high: whole.high.to_array(),
        lamp: if items.len() == 1 { items[0].1 } else { BRANCH },
    });
    if items.len() == 1 {
        return;
    }
    let middle = |bounds: &Bounds| bounds.low + bounds.high;
    let (low, high) = items.iter().fold(
        (Vec3::INFINITY, Vec3::NEG_INFINITY),
        |(low, high), (bounds, _)| (low.min(middle(bounds)), high.max(middle(bounds))),
    );
    let axis = (high - low).max_position();
    let half = items.len() / 2;
    items.select_nth_unstable_by(half, |(a, _), (b, _)| middle(a)[axis].total_cmp(&middle(b)[axis]));
    let (left, right) = items.split_at_mut(half);
    split(left, nodes);
    split(right, nodes);
    nodes[place].next = nodes.len() as u32;
}

#[cfg(test)]
mod tests {
    use super::*;
    use thrust_core::Random;

    fn walk(nodes: &[LampNode], place: Vec3) -> (Vec<u32>, usize) {
        let (mut found, mut index, mut steps) = (Vec::new(), 0, 0);
        while index < nodes.len() {
            let node = &nodes[index];
            let inside = place.cmpge(node.low.into()).all() && place.cmple(node.high.into()).all();
            if node.lamp != BRANCH && inside {
                found.push(node.lamp);
            }
            index = if inside { index + 1 } else { node.next as usize };
            steps += 1;
        }
        found.sort_unstable();
        (found, steps)
    }

    #[test]
    fn the_walk_finds_exactly_the_lamps_in_reach() {
        let mut random = Random::new(3);
        let mut spot = |size: f32| {
            Vec3::new(
                random.range(-size, size),
                random.range(-3.0, 3.0),
                random.range(-size, size),
            )
        };
        let bounds: Vec<_> = (0..1000)
            .map(|index| (index % 7 != 0).then(|| Bounds::ball(spot(100.0), 5.0)))
            .collect();
        let mut tree = Tree::new(bounds.len());
        tree.build(&bounds);
        let mut total = 0;
        for _ in 0..200 {
            let place = spot(100.0);
            let expected: Vec<u32> = (0..)
                .zip(&bounds)
                .filter(|(_, bounds)| {
                    bounds
                        .is_some_and(|bounds| place.cmpge(bounds.low).all() && place.cmple(bounds.high).all())
                })
                .map(|(index, _)| index)
                .collect();
            let (found, steps) = walk(tree.nodes(), place);
            assert_eq!(found, expected);
            total += steps;
        }
        assert!(total / 200 < 80, "{} steps on average", total / 200);
    }

    #[test]
    fn a_cone_is_tighter_than_its_ball_and_holds_every_ray() {
        let mut random = Random::new(5);
        for _ in 0..200 {
            let mut unit = || {
                Vec3::new(
                    random.range(-1.0, 1.0),
                    random.range(-1.0, 1.0),
                    random.range(-1.0, 1.0),
                )
            };
            let axis = unit().normalize_or(Vec3::X);
            let bounds = Bounds::cone(Vec3::ONE, 4.0, axis, 0.5);
            for _ in 0..50 {
                let ray = (axis + unit() * 0.5).normalize();
                if ray.dot(axis) >= 0.5f32.cos() {
                    let end = Vec3::ONE + ray * 4.0;
                    assert!(end.cmpge(bounds.low).all() && end.cmple(bounds.high).all());
                }
            }
            let ball = Bounds::ball(Vec3::ONE, 4.0);
            assert!(
                (bounds.high - bounds.low).element_product() < (ball.high - ball.low).element_product() * 0.6
            );
        }
    }
}
