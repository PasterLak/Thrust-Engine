use crate::access::{Conflict, SystemAccess};
use crate::component::IdSet;
use crate::system::{IntoSystem, System};
use crate::world::World;
use std::cell::UnsafeCell;
use std::ops::Range;
use std::time::{Duration, Instant};
use thrust_core::{Error, Fnv, Result};
use thrust_jobs::{JobGraph, Jobs, JobsError};

const TICKS_PER_NODE: u64 = 1 << 20;
const REPORTED_CONFLICTS: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SystemId(u32);

#[derive(Default)]
pub struct ScheduleBuilder {
    systems: Vec<Box<dyn System>>,
    edges: Vec<(u32, u32)>,
}

struct Node {
    system: Box<dyn System>,
    commands: bool,
    tick: u64,
    outcome: Result<()>,
    spent: Duration,
}

struct Slot<T>(UnsafeCell<T>);

unsafe impl<T: Send> Sync for Slot<T> {}

struct SyncPoint {
    systems: Range<usize>,
    tick: u64,
    outcome: Result<()>,
}

struct WorldPointer(*mut World);

unsafe impl Sync for WorldPointer {}

impl WorldPointer {
    fn get(&self) -> *mut World {
        self.0
    }
}

pub struct Schedule {
    nodes: Box<[Slot<Node>]>,
    syncs: Box<[Slot<SyncPoint>]>,
    graph: JobGraph,
    world: u64,
    measures: bool,
}

fn graph_error(error: JobsError) -> Error {
    Error::new(error.code(), error)
}

impl ScheduleBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add<Marker>(&mut self, system: impl IntoSystem<Marker>) -> SystemId {
        self.systems.push(system.into_system());
        SystemId(self.systems.len() as u32 - 1)
    }

    pub fn order(&mut self, before: SystemId, after: SystemId) -> &mut Self {
        self.edges.push((before.0, after.0));
        self
    }

    pub fn chain(&mut self, systems: &[SystemId]) -> &mut Self {
        for pair in systems.windows(2) {
            self.order(pair[0], pair[1]);
        }
        self
    }

    #[doc(hidden)]
    #[inline]
    pub fn wrap_systems(&mut self, wrap: fn(Box<dyn System>) -> Box<dyn System>) {
        let systems = std::mem::take(&mut self.systems);
        self.systems = systems.into_iter().map(wrap).collect();
    }

    pub fn build(mut self, world: &mut World) -> Result<Schedule> {
        let count = self.systems.len();
        let order = JobGraph::new(count, &self.edges).map_err(graph_error)?;
        let mut accesses = Vec::with_capacity(count);
        for index in 0..count {
            let name = self.systems[index].name();
            let twins = self.systems[..index]
                .iter()
                .filter(|other| other.name() == name)
                .count();
            let seed = Fnv::default()
                .write(&world.seed.to_le_bytes())
                .write(name.as_bytes())
                .write(&(twins as u64).to_le_bytes())
                .finish();
            let mut access = SystemAccess::default();
            self.systems[index]
                .init(world, &mut access, seed)
                .map_err(|error| in_system(name, error))?;
            accesses.push(access);
        }
        self.reject_conflicts(&order, &accesses, world)?;
        self.assemble(&order, &accesses, world.id)
    }

    fn reject_conflicts(&self, order: &JobGraph, accesses: &[SystemAccess], world: &World) -> Result<()> {
        let mut later = vec![IdSet::default(); accesses.len()];
        for &node in order.order().iter().rev() {
            let mut reached = IdSet::default();
            for &after in order.successors(node) {
                reached.insert(after);
                reached.union(&later[after as usize]);
            }
            later[node as usize] = reached;
        }
        let mut found = Vec::new();
        for second in 0..accesses.len() {
            for first in 0..second {
                if later[first].contains(second as u32) || later[second].contains(first as u32) {
                    continue;
                }
                let subject = match accesses[first].conflict(&accesses[second]) {
                    None => continue,
                    Some(Conflict::World) => "the world",
                    Some(Conflict::Component(id)) => world.components[id as usize].name,
                    Some(Conflict::Resource(id)) => world.resource_names[id as usize],
                };
                let names = (self.systems[first].name(), self.systems[second].name());
                found.push(format!("{} and {} share {subject}", names.0, names.1));
            }
        }
        if found.is_empty() {
            return Ok(());
        }
        let total = found.len();
        found.truncate(REPORTED_CONFLICTS);
        Err(Error::new(
            "ecs.unordered_conflict",
            format_args!("{total} system pairs need an order: {}", found.join("; ")),
        ))
    }

    fn assemble(self, order: &JobGraph, accesses: &[SystemAccess], world: u64) -> Result<Schedule> {
        let count = self.systems.len();
        let mut stage = vec![0usize; count];
        for &node in order.order() {
            let next = stage[node as usize] + usize::from(accesses[node as usize].commands);
            for &after in order.successors(node) {
                let after = &mut stage[after as usize];
                *after = next.max(*after);
            }
        }
        let mut sorted = order.order().to_vec();
        sorted.sort_by_key(|&node| stage[node as usize]);
        let sync_count = (0..count)
            .map(|node| stage[node] + usize::from(accesses[node].commands))
            .max()
            .unwrap_or(0);

        let mut position = vec![0u32; count];
        for (index, &node) in sorted.iter().enumerate() {
            position[node as usize] = index as u32;
        }
        let mut edges: Vec<_> = self
            .edges
            .iter()
            .map(|&(before, after)| (position[before as usize], position[after as usize]))
            .collect();
        let mut syncs = Vec::with_capacity(sync_count);
        for sync in 0..sync_count {
            let start = sorted.partition_point(|&node| stage[node as usize] < sync);
            let end = sorted.partition_point(|&node| stage[node as usize] <= sync);
            let next = sorted.partition_point(|&node| stage[node as usize] <= sync + 1);
            let id = (count + sync) as u32;
            edges.extend((start..end).map(|before| (before as u32, id)));
            edges.extend((end..next).map(|after| (id, after as u32)));
            if sync + 1 < sync_count {
                edges.push((id, id + 1));
            }
            syncs.push(Slot(UnsafeCell::new(SyncPoint {
                systems: start..end,
                tick: (end + sync) as u64 * TICKS_PER_NODE,
                outcome: Ok(()),
            })));
        }
        let mut systems: Vec<_> = self.systems.into_iter().map(Some).collect();
        let nodes = sorted
            .iter()
            .enumerate()
            .filter_map(|(index, &node)| {
                Some(Slot(UnsafeCell::new(Node {
                    system: systems[node as usize].take()?,
                    commands: accesses[node as usize].commands,
                    tick: (index + stage[node as usize]) as u64 * TICKS_PER_NODE,
                    outcome: Ok(()),
                    spent: Duration::ZERO,
                })))
            })
            .collect();
        Ok(Schedule {
            nodes,
            graph: JobGraph::new(count + sync_count, &edges).map_err(graph_error)?,
            syncs: syncs.into(),
            world,
            measures: false,
        })
    }
}

impl Schedule {
    pub fn system_names(&mut self) -> impl Iterator<Item = &'static str> + '_ {
        self.nodes.iter_mut().map(|node| node.0.get_mut().system.name())
    }

    pub fn measure(&mut self, wanted: bool) {
        self.measures = wanted && !cfg!(target_family = "wasm");
        for node in &mut self.nodes {
            node.0.get_mut().spent = Duration::ZERO;
        }
    }

    pub fn times(&mut self) -> impl Iterator<Item = (&'static str, Duration)> + '_ {
        self.nodes.iter_mut().map(|node| {
            let node = node.0.get_mut();
            (node.system.name(), node.spent)
        })
    }

    pub fn run(&mut self, world: &mut World, jobs: &Jobs) -> Result<()> {
        if world.id != self.world {
            return Err(Error::new(
                "ecs.other_world",
                "the schedule belongs to another world",
            ));
        }
        let Self {
            nodes,
            syncs,
            graph,
            measures,
            ..
        } = self;
        let measures = *measures;
        let first_tick = world.tick;
        world.runs += 1;
        let pointer = WorldPointer(world);
        jobs.run_graph(graph, |index| {
            if let Some(node) = nodes.get(index) {
                let node = unsafe { &mut *node.0.get() };
                let start = measures.then(Instant::now);
                node.outcome = unsafe { node.system.run(pointer.get(), jobs, first_tick + node.tick) };
                if let Some(start) = start {
                    node.spent = start.elapsed();
                }
            } else {
                let sync = unsafe { &mut *syncs[index - nodes.len()].0.get() };
                let world = unsafe { &mut *pointer.get() };
                world.tick = first_tick + sync.tick;
                sync.outcome = Ok(());
                for node in &nodes[sync.systems.clone()] {
                    let node = unsafe { &mut *node.0.get() };
                    if node.commands {
                        let start = measures.then(Instant::now);
                        let outcome = node.system.apply(world);
                        if let Some(start) = start {
                            node.spent += start.elapsed();
                        }
                        sync.outcome = std::mem::replace(&mut sync.outcome, Ok(())).and(outcome);
                    }
                }
            }
        });
        world.tick = first_tick + (nodes.len() + syncs.len()) as u64 * TICKS_PER_NODE;
        for node in &mut *nodes {
            let node = node.0.get_mut();
            std::mem::replace(&mut node.outcome, Ok(()))
                .map_err(|error| in_system(node.system.name(), error))?;
        }
        for sync in &mut *syncs {
            std::mem::replace(&mut sync.0.get_mut().outcome, Ok(()))?;
        }
        Ok(())
    }
}

fn in_system(name: &str, error: Error) -> Error {
    Error::new(error.code, format_args!("{name}: {}", error.message))
}
