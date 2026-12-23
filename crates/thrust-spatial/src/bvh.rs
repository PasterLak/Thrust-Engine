use crate::stack::Stack;
use crate::{Aabb, Frustum, Ray};
use thrust_core::math::Vec3;

const BINS: usize = 16;
const LEAF: usize = 4;
const TRAVERSAL_COST: f32 = 1.0;

#[derive(Clone, Copy)]
struct Node {
    min: Vec3,
    first: u32,
    max: Vec3,
    count: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RayHit {
    pub item: u32,
    pub distance: f32,
}

#[derive(Default)]
pub struct Bvh {
    nodes: Vec<Node>,
    items: Vec<u32>,
    bounds: Vec<Aabb>,
}

impl Node {
    fn new(bounds: Aabb, first: usize, count: usize) -> Self {
        Self {
            min: bounds.min,
            first: first as u32,
            max: bounds.max,
            count: count as u32,
        }
    }

    #[inline]
    fn bounds(&self) -> Aabb {
        Aabb {
            min: self.min,
            max: self.max,
        }
    }

    #[inline]
    fn range(&self) -> std::ops::Range<usize> {
        self.first as usize..(self.first + self.count) as usize
    }
}

impl Bvh {
    pub fn build(source: &[Aabb]) -> Self {
        if source.is_empty() {
            return Self::default();
        }
        let mut items: Vec<(Aabb, Vec3, u32)> = source
            .iter()
            .zip(0..)
            .map(|(bounds, index)| (*bounds, bounds.center(), index))
            .collect();
        let mut nodes = Vec::with_capacity(source.len());
        nodes.push(Node::new(enclose(&items), 0, items.len()));
        let mut open = vec![0usize];
        while let Some(index) = open.pop() {
            let node = nodes[index];
            let range = node.range();
            let Some(middle) = split(&mut items[range.clone()], node.bounds().half_area()) else {
                continue;
            };
            let (start, end, middle) = (range.start, range.end, range.start + middle);
            let child = nodes.len();
            nodes.push(Node::new(enclose(&items[start..middle]), start, middle - start));
            nodes.push(Node::new(enclose(&items[middle..end]), middle, end - middle));
            nodes[index].first = child as u32;
            nodes[index].count = 0;
            open.extend([child, child + 1]);
        }
        Self {
            nodes,
            bounds: items.iter().map(|item| item.0).collect(),
            items: items.iter().map(|item| item.2).collect(),
        }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn refit(&mut self, source: &[Aabb]) {
        assert_eq!(source.len(), self.items.len(), "refit needs the same items");
        for (bounds, item) in self.bounds.iter_mut().zip(&self.items) {
            *bounds = source[*item as usize];
        }
        for index in (0..self.nodes.len()).rev() {
            let node = self.nodes[index];
            let bounds = if node.count > 0 {
                self.bounds[node.range()]
                    .iter()
                    .fold(Aabb::EMPTY, |all, next| all.union(next))
            } else {
                let child = node.first as usize;
                self.nodes[child].bounds().union(&self.nodes[child + 1].bounds())
            };
            (self.nodes[index].min, self.nodes[index].max) = (bounds.min, bounds.max);
        }
    }

    pub fn query(&self, bounds: &Aabb, visit: impl FnMut(u32)) {
        self.visit(|candidate| candidate.overlaps(bounds), visit);
    }

    pub fn query_radius(&self, center: Vec3, radius: f32, visit: impl FnMut(u32)) {
        self.visit(
            |candidate| candidate.distance_squared(center) <= radius * radius,
            visit,
        );
    }

    pub fn query_frustum(&self, frustum: &Frustum, visit: impl FnMut(u32)) {
        self.visit(|candidate| frustum.overlaps(candidate), visit);
    }

    #[inline]
    fn visit(&self, accept: impl Fn(&Aabb) -> bool, mut visit: impl FnMut(u32)) {
        if !self.nodes.first().is_some_and(|root| accept(&root.bounds())) {
            return;
        }
        let mut stack = Stack::with(0u32);
        while let Some(index) = stack.pop() {
            let node = &self.nodes[index as usize];
            if node.count > 0 {
                for slot in node.range() {
                    if accept(&self.bounds[slot]) {
                        visit(self.items[slot]);
                    }
                }
                continue;
            }
            for child in [node.first + 1, node.first] {
                if accept(&self.nodes[child as usize].bounds()) {
                    stack.push(child);
                }
            }
        }
    }

    pub fn raycast(
        &self,
        ray: &Ray,
        limit: f32,
        mut intersect: impl FnMut(u32, f32) -> Option<f32>,
    ) -> Option<RayHit> {
        let root = self.nodes.first()?;
        let mut closest = limit;
        let mut hit = None;
        let mut stack = Stack::with((0u32, ray.enter(&root.bounds(), limit)?));
        while let Some((index, near)) = stack.pop() {
            if near > closest {
                continue;
            }
            let node = &self.nodes[index as usize];
            if node.count > 0 {
                for slot in node.range() {
                    if ray.enter(&self.bounds[slot], closest).is_none() {
                        continue;
                    }
                    let item = self.items[slot];
                    if let Some(distance) = intersect(item, closest)
                        && distance <= closest
                    {
                        closest = distance;
                        hit = Some(RayHit { item, distance });
                    }
                }
                continue;
            }
            let children = [node.first, node.first + 1]
                .map(|child| (child, ray.enter(&self.nodes[child as usize].bounds(), closest)));
            match children {
                [(a, Some(near_a)), (b, Some(near_b))] => {
                    let (first, second) = if near_a <= near_b {
                        ((a, near_a), (b, near_b))
                    } else {
                        ((b, near_b), (a, near_a))
                    };
                    stack.push(second);
                    stack.push(first);
                }
                [(child, Some(near)), _] | [_, (child, Some(near))] => stack.push((child, near)),
                _ => {}
            }
        }
        hit
    }
}

fn enclose(items: &[(Aabb, Vec3, u32)]) -> Aabb {
    items.iter().fold(Aabb::EMPTY, |all, item| all.union(&item.0))
}

fn split(items: &mut [(Aabb, Vec3, u32)], area: f32) -> Option<usize> {
    if items.len() <= LEAF {
        return None;
    }
    let mut centers = Aabb::EMPTY;
    items.iter().for_each(|item| centers.include(item.1));
    let size = centers.max - centers.min;
    if size.max_element() <= 0.0 {
        return Some(items.len() / 2);
    }
    let scale = Vec3::splat(BINS as f32 * 0.9999) / size.max(Vec3::splat(1e-30));
    let mut bins = [[(Aabb::EMPTY, 0u32); BINS]; 3];
    for (bounds, center, _) in items.iter() {
        let slots = ((*center - centers.min) * scale).as_uvec3().to_array();
        for (axis, slot) in slots.into_iter().enumerate() {
            let bin = &mut bins[axis][(slot as usize).min(BINS - 1)];
            bin.0 = bin.0.union(bounds);
            bin.1 += 1;
        }
    }
    let mut best = (f32::INFINITY, 0, 0);
    for (axis, bins) in bins.iter().enumerate() {
        let mut right_cost = [0.0; BINS];
        let mut right = (Aabb::EMPTY, 0u32);
        for index in (1..BINS).rev() {
            right = (right.0.union(&bins[index].0), right.1 + bins[index].1);
            right_cost[index] = if right.1 == 0 {
                f32::INFINITY
            } else {
                right.0.half_area() * right.1 as f32
            };
        }
        let mut left = (Aabb::EMPTY, 0u32);
        for index in 1..BINS {
            left = (left.0.union(&bins[index - 1].0), left.1 + bins[index - 1].1);
            if left.1 > 0 {
                let cost = left.0.half_area() * left.1 as f32 + right_cost[index];
                if cost < best.0 {
                    best = (cost, axis, index);
                }
            }
        }
    }
    let (cost, axis, border) = best;
    if items.len() <= LEAF * 2 && cost + TRAVERSAL_COST * area >= area * items.len() as f32 {
        return None;
    }
    let side = |center: &Vec3| (((center[axis] - centers.min[axis]) * scale[axis]) as usize).min(BINS - 1);
    let mut middle = 0;
    for index in 0..items.len() {
        if side(&items[index].1) < border {
            items.swap(index, middle);
            middle += 1;
        }
    }
    Some(if middle == 0 || middle == items.len() {
        items.len() / 2
    } else {
        middle
    })
}
