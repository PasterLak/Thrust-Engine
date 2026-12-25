use crate::mesh::{Mesh, PolyId, Portal, Rect, Spot, flat};
use crate::nodes::{Entry, Node, Nodes};
use crate::path::{Gate, Path, pull};
use crate::raster::NONE;
use crate::shape::Costs;
use thrust_core::math::{Vec2, Vec3};
use thrust_core::world::Shift;

const HAIR: f32 = 1e-5;
const PROBED: usize = 64;
const PROBE_AFTER: usize = 128;
const VAIN: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Idle,
    Running,
    Found,
    Nearest,
}

pub struct Search {
    pub(crate) nodes: Nodes,
    pub(crate) gates: Vec<Gate>,
    pub(crate) from: Option<Spot>,
    pub(crate) to: Option<Spot>,
    pub(crate) costs: Costs,
    pub(crate) reached: Option<u32>,
    pub(crate) version: u32,
    best: f32,
    spent: usize,
    improved: usize,
    isolated: bool,
    probe: Vec<PolyId>,
    progress: Progress,
}

fn cross(a: Vec2, b: Vec2) -> f32 {
    a.perp_dot(b)
}

fn over(line: f32, axis: usize, along: f32) -> Vec2 {
    let mut spot = Vec2::splat(line);
    spot[1 - axis] = along;
    spot
}

fn seen_through(node: &Node, ends: [Vec2; 2]) -> Result<[Vec2; 2], Vec2> {
    let root = node.root;
    let [a, b] = node.seen.map(|end| end - root);
    let turn = cross(a, b);
    if turn.abs() < HAIR {
        let nearer = if a.length_squared() <= b.length_squared() {
            0
        } else {
            1
        };
        let between = a.dot(b) <= HAIR;
        return if between { Ok(ends) } else { Err(node.seen[nearer]) };
    }
    let sign = turn.signum();
    let first = ends.map(|end| sign * cross(a, end - root));
    let second = ends.map(|end| sign * cross(end - root, b));
    let (mut low, mut high) = (0.0f32, 1.0f32);
    for (values, end) in [(first, 0), (second, 1)] {
        let [from, to] = values;
        if from < -HAIR && to < -HAIR {
            return Err(node.seen[end]);
        }
        if from < 0.0 && to > from {
            low = low.max(-from / (to - from));
        }
        if to < 0.0 && from > to {
            high = high.min(from / (from - to));
        }
    }
    if low > high {
        let nearer = usize::from(first[0].min(first[1]) >= second[0].min(second[1]));
        return Err(node.seen[nearer]);
    }
    Ok([
        ends[0].lerp(ends[1], low.min(1.0)),
        ends[0].lerp(ends[1], high.max(0.0)),
    ])
}

fn through(root: Vec2, seen: [Vec2; 2], axis: usize, goal: Option<Vec2>) -> Vec2 {
    let line = seen[0][axis];
    let along = 1 - axis;
    let (low, high) = (
        seen[0][along].min(seen[1][along]),
        seen[0][along].max(seen[1][along]),
    );
    let mut at = root[along];
    if let Some(goal) = goal {
        let (near, far) = ((line - root[axis]).abs(), (goal[axis] - line).abs());
        if near + far > HAIR {
            at += (goal[along] - at) * near / (near + far);
        }
    }
    over(line, axis, at.clamp(low, high))
}

impl Search {
    pub fn new(most_nodes: usize) -> Self {
        Self {
            nodes: Nodes::new(most_nodes),
            gates: Vec::with_capacity(most_nodes + 1),
            from: None,
            to: None,
            costs: Costs::default(),
            reached: None,
            version: 0,
            best: f32::INFINITY,
            spent: 0,
            improved: 0,
            isolated: false,
            probe: Vec::with_capacity(PROBED),
            progress: Progress::Idle,
        }
    }

    pub(crate) fn flooding(most_nodes: usize) -> Self {
        Self {
            gates: Vec::new(),
            ..Self::new(most_nodes)
        }
    }

    pub(crate) fn rest_idle(&mut self) {
        self.progress = Progress::Idle;
    }

    pub fn memory(&self) -> usize {
        self.nodes.memory() + self.gates.capacity() * size_of::<Gate>()
    }

    pub fn progress(&self) -> Progress {
        self.progress
    }

    pub fn visited(&self) -> usize {
        self.nodes.list.len()
    }

    pub fn begin(&mut self, mesh: &Mesh, from: Spot, to: Spot, costs: &Costs) {
        self.start(mesh, from, Some(to), costs);
    }

    pub(crate) fn start(&mut self, mesh: &Mesh, from: Spot, to: Option<Spot>, costs: &Costs) {
        self.nodes.clear();
        (self.from, self.to, self.costs) = (Some(from), to, *costs);
        (self.reached, self.best) = (None, f32::INFINITY);
        (self.spent, self.improved, self.isolated) = (0, 0, false);
        self.version = mesh.version();
        self.progress = Progress::Running;
        let start = Node::new(from.poly, None, Entry::Start, flat(from.place), 0.0);
        self.nodes.offer(start);
    }

    fn renew(&mut self, mesh: &Mesh) {
        let shape = mesh.shape();
        let reach = Vec3::new(shape.radius * 4.0, shape.height, shape.radius * 4.0);
        let again = |spot: Option<Spot>| spot.and_then(|spot| mesh.nearest(spot.place, reach));
        let costs = self.costs;
        match (again(self.from), self.to.map(|to| again(Some(to)))) {
            (Some(from), None) => self.start(mesh, from, None, &costs),
            (Some(from), Some(Some(to))) => self.start(mesh, from, Some(to), &costs),
            _ => self.progress = Progress::Idle,
        }
    }

    pub fn step(&mut self, mesh: &Mesh, mut budget: usize) -> Progress {
        self.run(mesh, &mut budget)
    }

    pub(crate) fn run(&mut self, mesh: &Mesh, budget: &mut usize) -> Progress {
        if self.progress == Progress::Running && self.version != mesh.version() {
            self.renew(mesh);
        }
        while *budget > 0 && self.progress == Progress::Running {
            *budget -= 1;
            self.spent += 1;
            if self.spent == PROBE_AFTER {
                self.isolated = self.cut_off(mesh);
            }
            if self.isolated && self.spent - self.improved > VAIN {
                self.progress = Progress::Nearest;
                break;
            }
            let Some(index) = self.nodes.pop() else {
                self.progress = Progress::Nearest;
                break;
            };
            self.expand(mesh, index);
        }
        self.progress
    }

    fn cut_off(&mut self, mesh: &Mesh) -> bool {
        let (Some(from), Some(to)) = (self.from, self.to) else {
            return false;
        };
        self.probe.clear();
        self.probe.push(to.poly);
        let mut next = 0;
        while let Some(poly) = self.probe.get(next).copied() {
            next += 1;
            let known = &mut self.probe;
            let mut open = !mesh.hops(poly).any(|hop| hop.enters);
            mesh.portals(poly, |portal| {
                if !known.contains(&portal.to) {
                    open &= known.len() < PROBED && portal.to != from.poly;
                    if open {
                        known.push(portal.to);
                    }
                }
                open
            });
            if !open {
                return false;
            }
        }
        true
    }

    fn expand(&mut self, mesh: &Mesh, index: u32) {
        let node = self.nodes.list[index as usize];
        let Some(rect) = mesh.rect(node.poly) else {
            return;
        };
        if let Some(goal) = self.to {
            if goal.poly == node.poly {
                self.reached = Some(index);
                self.progress = Progress::Found;
                return;
            }
            let away = rect.closest(goal.place).distance_squared(goal.place);
            if away < self.best {
                self.best = away;
                self.improved = self.spent;
                self.reached = Some(index);
            }
        }
        let factor = self.costs.of(rect.area);
        mesh.portals(node.poly, |portal| {
            if portal.to != node.origin || node.parent == NONE {
                self.enter(mesh, index, &node, &rect, factor, portal);
            }
            true
        });
        let flood = self.to.is_none();
        for hop in mesh.hops(node.poly) {
            let (usable, here, there) = (if flood { hop.enters } else { hop.leaves }, hop.here, hop.there);
            if !usable {
                continue;
            }
            let (here, there) = (mesh.local(here), mesh.local(there));
            let shape = mesh.shape();
            let reach = Vec3::new(1.0, shape.step * 2.0, 1.0);
            let Some(end) = mesh.nearest(there, reach) else {
                continue;
            };
            let paid = node.paid
                + (node.root.distance(node.near) + node.near.distance(flat(here))) * factor
                + hop.cost;
            let entry = Entry::Jump {
                from: here,
                to: end.place,
                kind: hop.kind,
            };
            let mut next = Node::new(end.poly, Some((index, node.poly)), entry, flat(end.place), paid);
            next.total = paid + self.rest(next.root);
            next.origin = if flood { next.poly } else { node.poly };
            if self.costs.of(mesh.area(end.poly)).is_finite() {
                self.nodes.offer(next);
            }
        }
    }

    fn rest(&self, from: Vec2) -> f32 {
        let goal = self.to.map(|goal| flat(goal.place));
        goal.map_or(0.0, |goal| goal.distance(from) * self.costs.least())
    }

    fn enter(&mut self, mesh: &Mesh, index: u32, node: &Node, rect: &Rect, factor: f32, portal: Portal) {
        let beyond = self.costs.of(mesh.area(portal.to));
        if !beyond.is_finite() {
            return;
        }
        let axis = portal.side & 1;
        let line = rect.edge(portal.side);
        let ends = [over(line, axis, portal.low), over(line, axis, portal.high)];
        let (mut root, mut paid) = (node.root, node.paid);
        let seen = match node.entry {
            Entry::Portal { .. } => seen_through(node, ends).unwrap_or_else(|corner| {
                paid += root.distance(corner) * factor;
                root = corner;
                ends
            }),
            _ => ends,
        };
        let goal = self.to.map(|goal| flat(goal.place));
        let near = through(root, seen, axis, goal);
        let entry = Entry::Portal {
            side: portal.side,
            line,
            low: portal.low,
            high: portal.high,
        };
        let mut next = Node::new(portal.to, Some((index, node.poly)), entry, root, paid);
        (next.seen, next.near) = (seen, near);
        next.total = paid + root.distance(near) * factor + self.rest(near);
        if self.to.is_none() {
            next.origin = next.poly;
        }
        if beyond != factor {
            next.paid += root.distance(near) * factor;
            next.root = near;
            next.seen = [near; 2];
        }
        self.nodes.offer(next);
    }

    pub fn finish(&mut self, mesh: &Mesh, path: &mut Path) -> bool {
        path.clear();
        let (Some(reached), Some(from), Some(goal)) = (self.reached, self.from, self.to) else {
            return false;
        };
        if self.version != mesh.version() || self.progress == Progress::Running {
            return false;
        }
        let found = self.progress == Progress::Found;
        self.gates.clear();
        let mut index = reached;
        while index != NONE {
            let node = &self.nodes.list[index as usize];
            self.gates.push(Gate {
                poly: node.poly,
                entry: node.entry,
            });
            index = node.parent;
        }
        self.gates.reverse();
        let last = self.nodes.list[reached as usize].poly;
        let end = match mesh.rect(last) {
            Some(rect) if !found => Spot {
                poly: last,
                place: rect.closest(goal.place),
            },
            _ => goal,
        };
        let whole = pull(mesh, &self.gates, from, end, path);
        path.tighten(mesh, &self.costs);
        path.complete = found && whole;
        true
    }

    pub fn path(&mut self, mesh: &Mesh, from: Vec3, to: Vec3, costs: &Costs, path: &mut Path) -> bool {
        path.clear();
        let shape = mesh.shape();
        let reach = Vec3::new(shape.radius * 4.0, shape.height, shape.radius * 4.0);
        let (Some(from), Some(to)) = (mesh.nearest(from, reach), mesh.nearest(to, reach)) else {
            return false;
        };
        self.begin(mesh, from, to, costs);
        self.step(mesh, usize::MAX);
        self.finish(mesh, path)
    }

    pub fn shift(&mut self, shift: Shift) {
        let away = shift.meters();
        for spot in [&mut self.from, &mut self.to].into_iter().flatten() {
            spot.place -= away;
        }
        let flat_away = flat(away);
        for node in &mut self.nodes.list {
            node.root -= flat_away;
            node.near -= flat_away;
            node.seen = node.seen.map(|end| end - flat_away);
            match &mut node.entry {
                Entry::Start => {}
                Entry::Portal {
                    side,
                    line,
                    low,
                    high,
                } => {
                    let axis = *side & 1;
                    *line -= flat_away[axis];
                    *low -= flat_away[1 - axis];
                    *high -= flat_away[1 - axis];
                }
                Entry::Jump { from, to, .. } => {
                    *from -= away;
                    *to -= away;
                }
            }
        }
    }
}
