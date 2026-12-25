use crate::mesh::PolyId;
use crate::raster::NONE;
use thrust_core::math::{Vec2, Vec3};

const SETTLED: u32 = u32::MAX - 1;

#[derive(Clone, Copy, Debug)]
pub(crate) enum Entry {
    Start,
    Portal {
        side: usize,
        line: f32,
        low: f32,
        high: f32,
    },
    Jump {
        from: Vec3,
        to: Vec3,
        kind: u32,
    },
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Node {
    pub poly: PolyId,
    pub parent: u32,
    pub origin: PolyId,
    pub entry: Entry,
    pub root: Vec2,
    pub paid: f32,
    pub seen: [Vec2; 2],
    pub near: Vec2,
    pub total: f32,
    heap: u32,
    cell: u32,
}

impl Node {
    pub fn new(poly: PolyId, parent: Option<(u32, PolyId)>, entry: Entry, root: Vec2, paid: f32) -> Self {
        let (parent, origin) = parent.unwrap_or((NONE, poly));
        Self {
            poly,
            parent,
            origin,
            entry,
            root,
            paid,
            seen: [root; 2],
            near: root,
            total: paid,
            heap: NONE,
            cell: 0,
        }
    }
}

pub(crate) struct Nodes {
    most: usize,
    pub list: Vec<Node>,
    table: Vec<u32>,
    heap: Vec<u32>,
}

impl Nodes {
    pub fn new(most: usize) -> Self {
        let most = most.clamp(16, 1 << 24);
        Self {
            most,
            list: Vec::with_capacity(most),
            table: vec![NONE; (most * 2).next_power_of_two()],
            heap: Vec::with_capacity(most),
        }
    }

    pub fn memory(&self) -> usize {
        self.list.capacity() * size_of::<Node>() + (self.table.capacity() + self.heap.capacity()) * 4
    }

    pub fn clear(&mut self) {
        for node in &self.list {
            self.table[node.cell as usize] = NONE;
        }
        self.list.clear();
        self.heap.clear();
    }

    fn slot(&self, poly: PolyId, origin: PolyId) -> usize {
        let mask = self.table.len() - 1;
        let key = |id: PolyId| u64::from(id.slot) << 16 | u64::from(id.poly);
        let key = (key(poly) ^ key(origin).rotate_left(29)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut slot = (key >> 32) as usize & mask;
        let other = |index: u32| {
            let node = &self.list[index as usize];
            node.poly != poly || node.origin != origin
        };
        while self.table[slot] != NONE && other(self.table[slot]) {
            slot = (slot + 1) & mask;
        }
        slot
    }

    pub fn find(&self, poly: PolyId) -> Option<&Node> {
        self.list.get(self.table[self.slot(poly, poly)] as usize)
    }

    pub fn offer(&mut self, mut node: Node) -> bool {
        let slot = self.slot(node.poly, node.origin);
        let index = self.table[slot];
        if index == NONE {
            if self.list.len() >= self.most {
                return false;
            }
            let index = self.list.len() as u32;
            self.table[slot] = index;
            node.heap = self.heap.len() as u32;
            node.cell = slot as u32;
            self.list.push(node);
            self.heap.push(index);
            self.rise(self.heap.len() - 1);
            return true;
        }
        let old = &mut self.list[index as usize];
        if old.heap != SETTLED && node.total < old.total {
            (node.heap, node.cell) = (old.heap, old.cell);
            *old = node;
            self.rise(node.heap as usize);
        }
        true
    }

    fn before(&self, a: usize, b: usize) -> bool {
        let key = |at: usize| (self.list[self.heap[at] as usize].total, self.heap[at]);
        let (a, b) = (key(a), key(b));
        a.0 < b.0 || (a.0 == b.0 && a.1 < b.1)
    }

    fn swap(&mut self, a: usize, b: usize) {
        self.heap.swap(a, b);
        for at in [a, b] {
            self.list[self.heap[at] as usize].heap = at as u32;
        }
    }

    fn rise(&mut self, mut at: usize) {
        while at > 0 && self.before(at, (at - 1) / 2) {
            self.swap(at, (at - 1) / 2);
            at = (at - 1) / 2;
        }
    }

    pub fn pop(&mut self) -> Option<u32> {
        let first = *self.heap.first()?;
        let last = self.heap.len() - 1;
        self.swap(0, last);
        self.heap.pop();
        self.list[first as usize].heap = SETTLED;
        let mut at = 0;
        loop {
            let child = at * 2 + 1;
            if child >= self.heap.len() {
                return Some(first);
            }
            let other = child + 1;
            let child = if other < self.heap.len() && self.before(other, child) {
                other
            } else {
                child
            };
            if !self.before(child, at) {
                return Some(first);
            }
            self.swap(child, at);
            at = child;
        }
    }
}
