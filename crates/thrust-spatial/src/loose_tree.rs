use crate::stack::Stack;
use crate::{Aabb, Frustum, Ray, Rect};
use std::marker::PhantomData;
use thrust_core::math::{Vec2, Vec3};

const NONE: u32 = u32::MAX;
const MAX_GROWTH: u32 = 24;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct LooseId {
    index: u32,
    generation: u32,
}

pub trait Space {
    type Point: Copy;
    type Bounds: Copy;
    type Children: Copy + AsRef<[u32]> + AsMut<[u32]>;
    const CHILDLESS: Self::Children;

    fn center(bounds: &Self::Bounds) -> Self::Point;
    fn extent(bounds: &Self::Bounds) -> f32;
    fn around(center: Self::Point, half: f32) -> Self::Bounds;
    fn gap(a: Self::Point, b: Self::Point) -> f32;
    fn corner(center: Self::Point, point: Self::Point) -> usize;
    fn toward(center: Self::Point, corner: usize, reach: f32) -> Self::Point;
}

pub struct Solid;
pub struct Flat;

pub type Octree = LooseTree<Solid>;
pub type Quadtree = LooseTree<Flat>;

impl Space for Solid {
    type Point = Vec3;
    type Bounds = Aabb;
    type Children = [u32; 8];
    const CHILDLESS: [u32; 8] = [NONE; 8];

    #[inline]
    fn center(bounds: &Aabb) -> Vec3 {
        bounds.center()
    }

    #[inline]
    fn extent(bounds: &Aabb) -> f32 {
        bounds.half().max_element()
    }

    #[inline]
    fn around(center: Vec3, half: f32) -> Aabb {
        Aabb::around(center, Vec3::splat(half))
    }

    #[inline]
    fn gap(a: Vec3, b: Vec3) -> f32 {
        (a - b).abs().max_element()
    }

    #[inline]
    fn corner(center: Vec3, point: Vec3) -> usize {
        point.cmpge(center).bitmask() as usize
    }

    #[inline]
    fn toward(center: Vec3, corner: usize, reach: f32) -> Vec3 {
        let side = |bit: usize| if corner & bit != 0 { reach } else { -reach };
        center + Vec3::new(side(1), side(2), side(4))
    }
}

impl Space for Flat {
    type Point = Vec2;
    type Bounds = Rect;
    type Children = [u32; 4];
    const CHILDLESS: [u32; 4] = [NONE; 4];

    #[inline]
    fn center(bounds: &Rect) -> Vec2 {
        bounds.center()
    }

    #[inline]
    fn extent(bounds: &Rect) -> f32 {
        bounds.half().max_element()
    }

    #[inline]
    fn around(center: Vec2, half: f32) -> Rect {
        Rect::around(center, Vec2::splat(half))
    }

    #[inline]
    fn gap(a: Vec2, b: Vec2) -> f32 {
        (a - b).abs().max_element()
    }

    #[inline]
    fn corner(center: Vec2, point: Vec2) -> usize {
        point.cmpge(center).bitmask() as usize
    }

    #[inline]
    fn toward(center: Vec2, corner: usize, reach: f32) -> Vec2 {
        let side = |bit: usize| if corner & bit != 0 { reach } else { -reach };
        center + Vec2::new(side(1), side(2))
    }
}

struct Node<S: Space> {
    center: S::Point,
    half: f32,
    children: S::Children,
    parent: u32,
    head: u32,
    population: u32,
}

struct Entry<S: Space> {
    bounds: S::Bounds,
    item: u32,
    node: u32,
    previous: u32,
    next: u32,
    generation: u32,
}

pub struct LooseTree<S: Space> {
    nodes: Vec<Node<S>>,
    entries: Vec<Entry<S>>,
    root: u32,
    free: u32,
    free_node: u32,
    minimum_half: f32,
    count: usize,
    space: PhantomData<S>,
}

impl<S: Space> LooseTree<S> {
    pub fn new(center: S::Point, size: f32, minimum_size: f32) -> Self {
        assert!(
            minimum_size > 0.0 && size >= minimum_size,
            "tree sizes must be positive and ordered"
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
            space: PhantomData,
        }
    }

    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn insert(&mut self, item: u32, bounds: &S::Bounds) -> LooseId {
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
        LooseId {
            index: id,
            generation: self.entries[id as usize].generation,
        }
    }

    pub fn remove(&mut self, id: LooseId) -> bool {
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

    pub fn update(&mut self, id: LooseId, bounds: &S::Bounds) -> bool {
        if !self.is_live(id) {
            return false;
        }
        let node = &self.nodes[self.entries[id.index as usize].node as usize];
        self.entries[id.index as usize].bounds = *bounds;
        if !(node.owns(bounds) && (node.half * 0.5 < S::extent(bounds) || self.is_smallest(node))) {
            self.unlink(id.index);
            self.link(id.index);
        }
        true
    }

    #[inline]
    fn visit(&self, accept: impl Fn(&S::Bounds) -> bool, mut visit: impl FnMut(u32)) {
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
            for (corner, child) in node.children.as_ref().iter().enumerate() {
                if *child != NONE && accept(&node.child_loose_bounds(corner)) {
                    stack.push(*child);
                }
            }
        }
    }

    fn is_live(&self, id: LooseId) -> bool {
        self.entries
            .get(id.index as usize)
            .is_some_and(|entry| entry.generation == id.generation && entry.node != NONE)
    }

    fn is_smallest(&self, node: &Node<S>) -> bool {
        node.half * 0.5 < self.minimum_half
    }

    fn link(&mut self, id: u32) {
        let bounds = self.entries[id as usize].bounds;
        let (center, extent) = (S::center(&bounds), S::extent(&bounds));
        self.grow(center, extent);
        let mut index = self.root;
        loop {
            self.nodes[index as usize].population += 1;
            let node = &self.nodes[index as usize];
            let descend = node.half * 0.5 >= extent.max(self.minimum_half) && node.covers(center);
            if !descend {
                break;
            }
            let corner = node.corner(center);
            index = match node.children.as_ref()[corner] {
                NONE => self.add_child(index, corner),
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

    fn add_child(&mut self, parent: u32, corner: usize) -> u32 {
        let node = &self.nodes[parent as usize];
        let half = node.half * 0.5;
        let node = Node::new(node.child_center(corner), half, parent);
        let child = self.allocate_node(node);
        self.nodes[parent as usize].children.as_mut()[corner] = child;
        child
    }

    fn allocate_node(&mut self, node: Node<S>) -> u32 {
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
        for child in self.nodes[parent as usize].children.as_mut() {
            if *child == index {
                *child = NONE;
            }
        }
        self.nodes[index as usize].parent = self.free_node;
        self.free_node = index;
    }

    fn grow(&mut self, center: S::Point, extent: f32) {
        for _ in 0..MAX_GROWTH {
            let root = &self.nodes[self.root as usize];
            if root.covers(center) && root.half >= extent || !S::gap(center, root.center).is_finite() {
                return;
            }
            let (half, old) = (root.half, root.center);
            let mut parent = Node::new(S::toward(old, S::corner(old, center), half), half * 2.0, NONE);
            if root.population == 0 {
                self.nodes[self.root as usize] = parent;
                continue;
            }
            parent.population = root.population;
            let within = parent.corner(old);
            parent.children.as_mut()[within] = self.root;
            let index = self.allocate_node(parent);
            self.nodes[self.root as usize].parent = index;
            self.root = index;
        }
    }
}

impl Octree {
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
}

impl Quadtree {
    pub fn query(&self, bounds: &Rect, visit: impl FnMut(u32)) {
        self.visit(|candidate| candidate.overlaps(bounds), visit);
    }

    pub fn query_radius(&self, center: Vec2, radius: f32, visit: impl FnMut(u32)) {
        self.visit(
            |candidate| candidate.distance_squared(center) <= radius * radius,
            visit,
        );
    }

    pub fn query_segment(&self, from: Vec2, to: Vec2, visit: impl FnMut(u32)) {
        self.visit(|candidate| candidate.is_crossed(from, to), visit);
    }
}

impl<S: Space> Node<S> {
    fn new(center: S::Point, half: f32, parent: u32) -> Self {
        Self {
            center,
            half,
            children: S::CHILDLESS,
            parent,
            head: NONE,
            population: 0,
        }
    }

    #[inline]
    fn covers(&self, point: S::Point) -> bool {
        S::gap(point, self.center) <= self.half
    }

    #[inline]
    fn owns(&self, bounds: &S::Bounds) -> bool {
        self.covers(S::center(bounds)) && S::extent(bounds) <= self.half
    }

    #[inline]
    fn child_center(&self, corner: usize) -> S::Point {
        S::toward(self.center, corner, self.half * 0.5)
    }

    #[inline]
    fn child_loose_bounds(&self, corner: usize) -> S::Bounds {
        S::around(self.child_center(corner), self.half)
    }

    #[inline]
    fn corner(&self, point: S::Point) -> usize {
        S::corner(self.center, point)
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
