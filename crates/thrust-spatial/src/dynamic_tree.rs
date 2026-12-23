use crate::stack::Stack;
use crate::{Aabb, Frustum, Ray, RayHit};
use thrust_core::math::Vec3;

const NONE: u32 = u32::MAX;
const FREE: u32 = u32::MAX - 1;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ProxyId {
    index: u32,
    generation: u32,
}

#[derive(Clone, Copy)]
struct Node {
    bounds: Aabb,
    parent: u32,
    children: [u32; 2],
    item: u32,
    generation: u32,
}

pub struct DynamicTree {
    nodes: Vec<Node>,
    root: u32,
    free: u32,
    count: usize,
    margin: f32,
}

impl Node {
    #[inline]
    fn is_leaf(&self) -> bool {
        self.children[0] == NONE
    }
}

impl DynamicTree {
    pub fn new(margin: f32) -> Self {
        Self {
            nodes: Vec::new(),
            root: NONE,
            free: NONE,
            count: 0,
            margin,
        }
    }

    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn insert(&mut self, item: u32, bounds: &Aabb) -> ProxyId {
        let leaf = self.allocate(Node {
            bounds: bounds.expand(self.margin),
            parent: NONE,
            children: [NONE; 2],
            item,
            generation: 0,
        });
        self.attach(leaf);
        self.count += 1;
        ProxyId {
            index: leaf,
            generation: self.nodes[leaf as usize].generation,
        }
    }

    pub fn remove(&mut self, id: ProxyId) -> bool {
        if !self.is_live(id) {
            return false;
        }
        self.detach(id.index);
        self.release(id.index);
        self.count -= 1;
        true
    }

    pub fn update(&mut self, id: ProxyId, bounds: &Aabb) -> bool {
        if !self.is_live(id) || self.nodes[id.index as usize].bounds.contains(bounds) {
            return false;
        }
        self.detach(id.index);
        self.nodes[id.index as usize].bounds = bounds.expand(self.margin);
        self.attach(id.index);
        true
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

    pub fn raycast(
        &self,
        ray: &Ray,
        limit: f32,
        mut intersect: impl FnMut(u32, f32) -> Option<f32>,
    ) -> Option<RayHit> {
        let near = ray.enter(&self.nodes.get(self.root as usize)?.bounds, limit)?;
        let mut closest = limit;
        let mut hit = None;
        let mut stack = Stack::with((self.root, near));
        while let Some((index, near)) = stack.pop() {
            if near > closest {
                continue;
            }
            let node = &self.nodes[index as usize];
            if node.is_leaf() {
                if let Some(distance) = intersect(node.item, closest)
                    && distance <= closest
                {
                    closest = distance;
                    hit = Some(RayHit {
                        item: node.item,
                        distance,
                    });
                }
                continue;
            }
            let [a, b] = node.children.map(|child| {
                let near = ray.enter(&self.nodes[child as usize].bounds, closest);
                (child, near.unwrap_or(f32::INFINITY))
            });
            let ordered = if a.1 <= b.1 { [b, a] } else { [a, b] };
            ordered
                .into_iter()
                .filter(|entry| entry.1.is_finite())
                .for_each(|entry| stack.push(entry));
        }
        hit
    }

    #[inline]
    fn visit(&self, accept: impl Fn(&Aabb) -> bool, mut visit: impl FnMut(u32)) {
        if self.root == NONE {
            return;
        }
        let mut stack = Stack::with(self.root);
        while let Some(index) = stack.pop() {
            let node = &self.nodes[index as usize];
            if !accept(&node.bounds) {
                continue;
            }
            if node.is_leaf() {
                visit(node.item);
            } else {
                stack.push(node.children[0]);
                stack.push(node.children[1]);
            }
        }
    }

    fn is_live(&self, id: ProxyId) -> bool {
        self.nodes
            .get(id.index as usize)
            .is_some_and(|node| node.generation == id.generation && node.is_leaf() && node.parent != FREE)
    }

    fn allocate(&mut self, node: Node) -> u32 {
        if self.free == NONE {
            self.nodes.push(node);
            return self.nodes.len() as u32 - 1;
        }
        let index = self.free;
        self.free = self.nodes[index as usize].item;
        let generation = self.nodes[index as usize].generation;
        self.nodes[index as usize] = Node { generation, ..node };
        index
    }

    fn release(&mut self, index: u32) {
        let next = self.free;
        let generation = self.nodes[index as usize].generation.wrapping_add(1);
        self.nodes[index as usize] = Node {
            bounds: Aabb::EMPTY,
            parent: FREE,
            children: [NONE; 2],
            item: next,
            generation,
        };
        self.free = index;
    }

    fn attach(&mut self, leaf: u32) {
        if self.root == NONE {
            self.nodes[leaf as usize].parent = NONE;
            self.root = leaf;
            return;
        }
        let bounds = self.nodes[leaf as usize].bounds;
        let sibling = self.find_sibling(&bounds);
        let old = self.nodes[sibling as usize];
        let parent = self.allocate(Node {
            bounds: bounds.union(&old.bounds),
            parent: old.parent,
            children: [sibling, leaf],
            item: NONE,
            generation: 0,
        });
        self.nodes[sibling as usize].parent = parent;
        self.nodes[leaf as usize].parent = parent;
        self.replace_child(old.parent, sibling, parent);
        self.refit(old.parent);
    }

    fn find_sibling(&self, bounds: &Aabb) -> u32 {
        let mut index = self.root;
        loop {
            let node = &self.nodes[index as usize];
            if node.is_leaf() {
                return index;
            }
            let combined = node.bounds.union(bounds).half_area();
            let here = 2.0 * combined;
            let inherited = 2.0 * (combined - node.bounds.half_area());
            let costs = node.children.map(|child| {
                let child = &self.nodes[child as usize];
                let union = child.bounds.union(bounds).half_area();
                inherited
                    + if child.is_leaf() {
                        union * 2.0
                    } else {
                        (union - child.bounds.half_area()) * 2.0
                    }
            });
            if here < costs[0] && here < costs[1] {
                return index;
            }
            index = node.children[usize::from(costs[1] < costs[0])];
        }
    }

    fn detach(&mut self, leaf: u32) {
        let parent = self.nodes[leaf as usize].parent;
        if parent == NONE {
            self.root = NONE;
            return;
        }
        let node = self.nodes[parent as usize];
        let sibling = node.children[usize::from(node.children[0] == leaf)];
        self.nodes[sibling as usize].parent = node.parent;
        self.replace_child(node.parent, parent, sibling);
        self.release(parent);
        self.refit(node.parent);
    }

    fn replace_child(&mut self, parent: u32, old: u32, new: u32) {
        if parent == NONE {
            self.root = new;
            return;
        }
        let children = &mut self.nodes[parent as usize].children;
        children[usize::from(children[1] == old)] = new;
    }

    fn refit(&mut self, mut index: u32) {
        while index != NONE {
            self.rotate(index);
            let [a, b] = self.nodes[index as usize].children;
            let bounds = self.nodes[a as usize]
                .bounds
                .union(&self.nodes[b as usize].bounds);
            self.nodes[index as usize].bounds = bounds;
            index = self.nodes[index as usize].parent;
        }
    }

    fn rotate(&mut self, index: u32) {
        let children = self.nodes[index as usize].children;
        let mut best = (0.0, 0, 0);
        for (side, child) in children.into_iter().enumerate() {
            let other = self.nodes[children[1 - side] as usize];
            if other.is_leaf() {
                continue;
            }
            let bounds = self.nodes[child as usize].bounds;
            for inner in 0..2 {
                let kept = self.nodes[other.children[1 - inner] as usize].bounds;
                let gain = other.bounds.half_area() - bounds.union(&kept).half_area();
                if gain > best.0 {
                    best = (gain, side, inner + 1);
                }
            }
        }
        let (_, side, inner) = best;
        if inner == 0 {
            return;
        }
        let (child, other) = (children[side], children[1 - side]);
        let grandchild = self.nodes[other as usize].children[inner - 1];
        self.nodes[index as usize].children[side] = grandchild;
        self.nodes[grandchild as usize].parent = index;
        self.nodes[other as usize].children[inner - 1] = child;
        self.nodes[child as usize].parent = other;
        let [a, b] = self.nodes[other as usize].children;
        self.nodes[other as usize].bounds = self.nodes[a as usize]
            .bounds
            .union(&self.nodes[b as usize].bounds);
    }
}
