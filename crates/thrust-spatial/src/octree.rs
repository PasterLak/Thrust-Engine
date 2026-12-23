use crate::stack::Stack;
use crate::{Aabb, Frustum, Ray};
use thrust_core::math::Vec3;

const NONE: u32 = u32::MAX;
const MAX_GROWTH: u32 = 24;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct OctreeId {
    index: u32,
    generation: u32,
}

struct Node {
    center: Vec3,
    half: f32,
    children: [u32; 8],
    parent: u32,
    head: u32,
    population: u32,
}

struct Entry {
    bounds: Aabb,
    item: u32,
    node: u32,
    previous: u32,
    next: u32,
    generation: u32,
}

pub struct Octree {
    nodes: Vec<Node>,
    entries: Vec<Entry>,
    root: u32,
    free: u32,
    free_node: u32,
    minimum_half: f32,
    count: usize,
}

impl Octree {
    pub fn new(center: Vec3, size: f32, minimum_size: f32) -> Self {
        assert!(
            minimum_size > 0.0 && size >= minimum_size,
            "octree sizes must be positive and ordered"
        );
        let root = Node::new(center, size * 0.5, NONE);
        Self {
            nodes: vec![root],
            entries: Vec::new(),
            root: 0,
            free: NONE,
            free_node: NONE,
            minimum_half: minimum_size * 0.5,
            count: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn insert(&mut self, item: u32, bounds: &Aabb) -> OctreeId {
        let mut entry = Entry {
            bounds: *bounds,
            item,
            node: NONE,
            previous: NONE,
            next: NONE,
            generation: 0,
        };
        let id = if self.free == NONE {
            self.entries.push(entry);
            self.entries.len() as u32 - 1
        } else {
            let id = self.free;
            self.free = self.entries[id as usize].next;
            entry.generation = self.entries[id as usize].generation;
            self.entries[id as usize] = entry;
            id
        };
        self.link(id);
        self.count += 1;
        OctreeId {
            index: id,
            generation: self.entries[id as usize].generation,
        }
    }

    pub fn remove(&mut self, id: OctreeId) -> bool {
        if !self.is_live(id) {
            return false;
        }
        self.unlink(id.index);
        let entry = &mut self.entries[id.index as usize];
        entry.node = NONE;
        entry.generation = entry.generation.wrapping_add(1);
        entry.next = self.free;
        self.free = id.index;
        self.count -= 1;
        true
    }

    pub fn update(&mut self, id: OctreeId, bounds: &Aabb) -> bool {
        if !self.is_live(id) {
            return false;
        }
        let node = &self.nodes[self.entries[id.index as usize].node as usize];
        self.entries[id.index as usize].bounds = *bounds;
        if !(node.owns(bounds) && (node.half * 0.5 < bounds.half().max_element() || self.is_smallest(node))) {
            self.unlink(id.index);
            self.link(id.index);
        }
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

    pub fn query_ray(&self, ray: &Ray, limit: f32, visit: impl FnMut(u32)) {
        self.visit(|candidate| ray.enter(candidate, limit).is_some(), visit);
    }

    #[inline]
    fn visit(&self, accept: impl Fn(&Aabb) -> bool, mut visit: impl FnMut(u32)) {
        let mut stack = Stack::with(self.root);
        while let Some(index) = stack.pop() {
            let node = &self.nodes[index as usize];
            let mut cursor = node.head;
            while cursor != NONE {
                let entry = &self.entries[cursor as usize];
                if accept(&entry.bounds) {
                    visit(entry.item);
                }
                cursor = entry.next;
            }
            for (octant, child) in node.children.iter().enumerate() {
                if *child != NONE && accept(&node.child_loose_bounds(octant)) {
                    stack.push(*child);
                }
            }
        }
    }

    fn is_live(&self, id: OctreeId) -> bool {
        self.entries
            .get(id.index as usize)
            .is_some_and(|entry| entry.generation == id.generation && entry.node != NONE)
    }

    fn is_smallest(&self, node: &Node) -> bool {
        node.half * 0.5 < self.minimum_half
    }

    fn link(&mut self, id: u32) {
        let bounds = self.entries[id as usize].bounds;
        let (center, extent) = (bounds.center(), bounds.half().max_element());
        self.grow(center, extent);
        let mut index = self.root;
        loop {
            self.nodes[index as usize].population += 1;
            let node = &self.nodes[index as usize];
            let descend = node.half * 0.5 >= extent.max(self.minimum_half) && node.covers(center);
            if !descend {
                break;
            }
            let octant = node.octant(center);
            index = match node.children[octant] {
                NONE => self.add_child(index, octant),
                child => child,
            };
        }
        let head = std::mem::replace(&mut self.nodes[index as usize].head, id);
        let entry = &mut self.entries[id as usize];
        (entry.node, entry.previous, entry.next) = (index, NONE, head);
        if head != NONE {
            self.entries[head as usize].previous = id;
        }
    }

    fn unlink(&mut self, id: u32) {
        let entry = &self.entries[id as usize];
        let (node, previous, next) = (entry.node, entry.previous, entry.next);
        match previous {
            NONE => self.nodes[node as usize].head = next,
            _ => self.entries[previous as usize].next = next,
        }
        if next != NONE {
            self.entries[next as usize].previous = previous;
        }
        let mut index = node;
        while index != NONE {
            self.nodes[index as usize].population -= 1;
            let parent = self.nodes[index as usize].parent;
            if self.nodes[index as usize].population == 0 && parent != NONE {
                self.release_node(index, parent);
            }
            index = parent;
        }
    }

    fn add_child(&mut self, parent: u32, octant: usize) -> u32 {
        let node = &self.nodes[parent as usize];
        let half = node.half * 0.5;
        let node = Node::new(node.child_center(octant), half, parent);
        let child = self.allocate_node(node);
        self.nodes[parent as usize].children[octant] = child;
        child
    }

    fn allocate_node(&mut self, node: Node) -> u32 {
        if self.free_node == NONE {
            self.nodes.push(node);
            return self.nodes.len() as u32 - 1;
        }
        let index = self.free_node;
        self.free_node = self.nodes[index as usize].parent;
        self.nodes[index as usize] = node;
        index
    }

    fn release_node(&mut self, index: u32, parent: u32) {
        for child in &mut self.nodes[parent as usize].children {
            if *child == index {
                *child = NONE;
            }
        }
        self.nodes[index as usize].parent = self.free_node;
        self.free_node = index;
    }

    fn grow(&mut self, center: Vec3, extent: f32) {
        for _ in 0..MAX_GROWTH {
            let root = &self.nodes[self.root as usize];
            if root.covers(center) && root.half >= extent || !center.is_finite() {
                return;
            }
            let (half, old) = (root.half, root.center);
            let toward = Vec3::select(center.cmpge(old), Vec3::ONE, Vec3::NEG_ONE);
            let mut parent = Node::new(old + toward * half, half * 2.0, NONE);
            if root.population == 0 {
                self.nodes[self.root as usize] = parent;
                continue;
            }
            parent.population = root.population;
            parent.children[parent.octant(old)] = self.root;
            let index = self.allocate_node(parent);
            self.nodes[self.root as usize].parent = index;
            self.root = index;
        }
    }
}

impl Node {
    fn new(center: Vec3, half: f32, parent: u32) -> Self {
        Self {
            center,
            half,
            children: [NONE; 8],
            parent,
            head: NONE,
            population: 0,
        }
    }

    #[inline]
    fn covers(&self, point: Vec3) -> bool {
        (point - self.center).abs().max_element() <= self.half
    }

    #[inline]
    fn owns(&self, bounds: &Aabb) -> bool {
        self.covers(bounds.center()) && bounds.half().max_element() <= self.half
    }

    #[inline]
    fn child_center(&self, octant: usize) -> Vec3 {
        let half = self.half * 0.5;
        let side = |bit: usize| if octant & bit != 0 { half } else { -half };
        self.center + Vec3::new(side(1), side(2), side(4))
    }

    #[inline]
    fn child_loose_bounds(&self, octant: usize) -> Aabb {
        Aabb::around(self.child_center(octant), Vec3::splat(self.half))
    }

    #[inline]
    fn octant(&self, point: Vec3) -> usize {
        point.cmpge(self.center).bitmask() as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_items_do_not_grow_the_node_pool() {
        let mut octree = Octree::new(Vec3::ZERO, 256.0, 1.0);
        let bounds =
            |step: usize| Aabb::around(Vec3::new(step as f32 * 0.7 - 120.0, 3.0, -9.0), Vec3::splat(0.4));
        let id = octree.insert(1, &bounds(0));
        let nodes = octree.nodes.len();
        (0..340).for_each(|step| assert!(octree.update(id, &bounds(step))));
        assert!(octree.nodes.len() <= nodes + 1);
        assert!(octree.remove(id));
        let next = octree.insert(2, &bounds(5));
        assert!(!octree.remove(id) && octree.remove(next));
    }
}
