use crate::latch::{Latch, PanicSlot};
use crate::pool::{Header, Seat, Task};
use crate::{Jobs, JobsError};
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

pub struct JobGraph {
    starts: Box<[u32]>,
    successors: Box<[u32]>,
    incoming: Box<[u32]>,
    waiting: Box<[AtomicU32]>,
    order: Box<[u32]>,
}

impl JobGraph {
    pub fn new(nodes: usize, edges: &[(u32, u32)]) -> Result<Self, JobsError> {
        let mut edges = edges.to_vec();
        edges.sort_unstable();
        edges.dedup();
        let mut starts = vec![0u32; nodes + 1];
        let mut incoming = vec![0u32; nodes];
        for &(before, after) in &edges {
            for node in [before, after] {
                if node as usize >= nodes {
                    return Err(JobsError::UnknownNode(node));
                }
            }
            starts[before as usize + 1] += 1;
            incoming[after as usize] += 1;
        }
        for node in 0..nodes {
            starts[node + 1] += starts[node];
        }
        let mut graph = Self {
            starts: starts.into(),
            successors: edges.iter().map(|&(_, after)| after).collect(),
            waiting: (0..nodes).map(|_| AtomicU32::new(0)).collect(),
            incoming: incoming.into(),
            order: Box::default(),
        };
        graph.order = graph.sort()?;
        Ok(graph)
    }

    pub fn order(&self) -> &[u32] {
        &self.order
    }

    pub fn successors(&self, node: u32) -> &[u32] {
        let node = node as usize;
        &self.successors[self.starts[node] as usize..self.starts[node + 1] as usize]
    }

    fn sort(&self) -> Result<Box<[u32]>, JobsError> {
        let mut incoming = self.incoming.clone();
        let mut ready: BinaryHeap<_> = self.roots().map(Reverse).collect();
        let mut order = Vec::with_capacity(incoming.len());
        while let Some(Reverse(node)) = ready.pop() {
            order.push(node);
            for &after in self.successors(node) {
                incoming[after as usize] -= 1;
                if incoming[after as usize] == 0 {
                    ready.push(Reverse(after));
                }
            }
        }
        if order.len() == incoming.len() {
            Ok(order.into())
        } else {
            Err(JobsError::Cycle)
        }
    }

    fn roots(&self) -> impl DoubleEndedIterator<Item = u32> {
        (0..self.incoming.len() as u32).filter(|&node| self.incoming[node as usize] == 0)
    }
}

#[repr(C)]
struct Run<'a, F> {
    header: Header,
    latch: Latch,
    graph: &'a JobGraph,
    body: &'a F,
    failed: AtomicBool,
    panic: PanicSlot,
}

impl<F: Fn(usize) + Sync> Run<'_, F> {
    unsafe fn start(header: *const Header, node: usize, seat: &Seat<'_>) {
        let state = header.cast::<Self>();
        let mut current = Some(node as u32);
        while let Some(node) = current.take() {
            let run = unsafe { &*state };
            if !run.failed.load(Ordering::Relaxed) && !run.panic.guard(|| (run.body)(node as usize)) {
                run.failed.store(true, Ordering::Relaxed);
            }
            for &after in run.graph.successors(node).iter().rev() {
                if run.graph.waiting[after as usize].fetch_sub(1, Ordering::AcqRel) == 1
                    && let Some(extra) = current.replace(after)
                {
                    unsafe { Self::submit(state, extra, seat) };
                }
            }
            unsafe { seat.release(&raw const (*state).latch) };
        }
    }

    unsafe fn submit(state: *const Self, node: u32, seat: &Seat<'_>) {
        let task = Task {
            header: state.cast(),
            index: node as usize,
        };
        if !seat.push(task) {
            unsafe { Self::start(task.header, task.index, seat) };
        }
    }
}

impl Jobs {
    pub fn run_graph(&self, graph: &mut JobGraph, body: impl Fn(usize) + Sync) {
        let entered = if graph.order.len() > 1 { self.enter() } else { None };
        let Some(entered) = entered else {
            graph.order.iter().for_each(|&node| body(node as usize));
            return;
        };
        run_parallel(&entered.seat, graph, &body);
    }
}

fn run_parallel<F: Fn(usize) + Sync>(seat: &Seat<'_>, graph: &mut JobGraph, body: &F) {
    for (waiting, &incoming) in graph.waiting.iter_mut().zip(&graph.incoming) {
        *waiting.get_mut() = incoming;
    }
    let graph = &*graph;
    let state = Run {
        header: Header { run: Run::<F>::start },
        latch: Latch::new(graph.order.len()),
        graph,
        body,
        failed: AtomicBool::new(false),
        panic: PanicSlot::default(),
    };
    let shared = &raw const state;
    for root in graph.roots().rev() {
        unsafe { Run::submit(shared, root, seat) };
    }
    unsafe { seat.work_until(&(*shared).latch) };
    state.panic.resume();
}
