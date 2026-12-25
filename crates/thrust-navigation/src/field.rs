use crate::mesh::{Mesh, Spot, flat};
use crate::nodes::Entry;
use crate::path::{ends, funnel};
use crate::search::{Progress, Search};
use crate::shape::Costs;
use thrust_core::math::{Vec2, Vec3, vec3};
use thrust_core::world::Shift;

const AHEAD: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Heading {
    pub place: Vec3,
    pub left: f32,
    pub leap: Option<(Vec3, u32)>,
    pub last: bool,
}

pub struct Field {
    now: Search,
    next: Search,
}

impl Field {
    pub fn new(most_nodes: usize) -> Self {
        Self {
            now: Search::flooding(most_nodes),
            next: Search::flooding(most_nodes),
        }
    }

    pub fn aim(&mut self, mesh: &Mesh, goal: Spot, costs: &Costs) {
        self.next.start(mesh, goal, None, costs);
    }

    pub fn goal(&self) -> Option<Vec3> {
        self.now.from.map(|spot| spot.place)
    }

    pub fn step(&mut self, mesh: &Mesh, budget: usize) -> bool {
        if self.next.progress() == Progress::Idle && self.now.from.is_some() && self.stale(mesh) {
            let reach = Vec3::splat(mesh.shape().height);
            let goal = self.goal().and_then(|place| mesh.nearest(place, reach));
            if let Some(goal) = goal {
                let costs = self.now.costs;
                self.aim(mesh, goal, &costs);
            }
        }
        if self.next.progress() == Progress::Running && self.next.step(mesh, budget) == Progress::Nearest {
            std::mem::swap(&mut self.now, &mut self.next);
            self.next.rest_idle();
        }
        self.next.progress() == Progress::Idle
    }

    pub fn stale(&self, mesh: &Mesh) -> bool {
        self.now.version != mesh.version()
    }

    pub fn memory(&self) -> usize {
        self.now.memory() + self.next.memory()
    }

    pub fn shift(&mut self, shift: Shift) {
        self.now.shift(shift);
        self.next.shift(shift);
    }

    pub fn heading(&self, mesh: &Mesh, spot: &Spot) -> Option<Heading> {
        let nodes = &self.now.nodes;
        let first = nodes.find(spot.poly)?;
        let here = flat(spot.place);
        let left = first.paid + first.root.distance(here);
        if let Entry::Jump { from, to, kind } = first.entry {
            return Some(Heading {
                place: to,
                left,
                leap: Some((from, kind)),
                last: false,
            });
        }
        let mut gates = [[Vec2::ZERO; 2]; AHEAD + 1];
        let mut polys = [spot.poly; AHEAD + 1];
        let (mut count, mut node, mut last) = (0, first, false);
        let mut leap = None;
        let end = loop {
            match node.entry {
                Entry::Start => {
                    last = true;
                    break node.root;
                }
                Entry::Jump { from, to, kind } => {
                    leap = Some((from, kind));
                    break flat(to);
                }
                Entry::Portal { .. } if count == AHEAD => break (node.seen[0] + node.seen[1]) * 0.5,
                Entry::Portal { .. } => {
                    gates[count] = ends(&node.entry, true)?;
                    node = nodes.list.get(node.parent as usize)?;
                    polys[count] = node.poly;
                    count += 1;
                }
            }
        };
        gates[count] = [end; 2];
        let mut found = (end, count);
        funnel(
            here,
            count + 1,
            |index| gates[index],
            |corner, index| {
                found = (corner, index);
                corner.distance_squared(here) < 1e-4
            },
        );
        let (corner, index) = found;
        let whole = index == count;
        let height = mesh
            .rect(polys[index.min(count.max(1) - 1)])
            .map_or(spot.place.y, |rect| rect.height(corner));
        Some(Heading {
            place: vec3(corner.x, height, corner.y),
            left,
            leap: leap.filter(|_| whole),
            last: last && whole,
        })
    }
}
