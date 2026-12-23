#![allow(clippy::unwrap_used)]

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;
use thrust_jobs::{JobGraph, Jobs, JobsConfig, JobsError};

const ROUNDS: usize = if cfg!(miri) { 3 } else { 2_000 };

fn pool(workers: usize) -> Jobs {
    Jobs::new(JobsConfig { workers, guests: 2 }).unwrap()
}

#[test]
fn every_index_is_visited_once() {
    for workers in [1, 2, 4, 16] {
        let jobs = pool(workers);
        for count in [0, 1, 7, 64, 1000] {
            let mut items = vec![0usize; count];
            jobs.for_each_chunk(&mut items, 7, |start, part| {
                for (offset, item) in part.iter_mut().enumerate() {
                    *item += start + offset + 1;
                }
            });
            assert!(items.iter().enumerate().all(|(index, item)| *item == index + 1));
        }
    }
}

#[test]
fn nested_loops_finish() {
    let jobs = pool(4);
    let total = AtomicUsize::new(0);
    for _ in 0..ROUNDS.min(200) {
        jobs.for_each_range(8, 1, |_| {
            jobs.for_each_range(8, 1, |range| {
                total.fetch_add(range.len(), Ordering::Relaxed);
            });
        });
    }
    assert_eq!(total.into_inner(), 64 * ROUNDS.min(200));
}

#[test]
fn reductions_combine_in_order_for_any_worker_count() {
    let value = |index: usize| 1.0 / (index as f32 + 0.3);
    let sum = |workers| {
        let mut scratch = Vec::new();
        pool(workers).reduce(
            1000,
            13,
            &mut scratch,
            |range| range.map(value).sum::<f32>(),
            |a, b| a + b,
        )
    };
    assert_eq!(sum(1).map(f32::to_bits), sum(7).map(f32::to_bits));
    assert!(
        pool(2)
            .reduce(0, 4, &mut Vec::new(), |_| 1, |a, b| a + b)
            .is_none()
    );
}

#[test]
fn graph_respects_dependencies() {
    let jobs = pool(4);
    let nodes = 90;
    let edges: Vec<_> = (0..nodes as u32)
        .flat_map(|node| [(node, node + 3), (node, node * 2 + 1)])
        .filter(|&(before, after)| before != after && after < nodes as u32)
        .collect();
    let mut graph = JobGraph::new(nodes, &edges).unwrap();
    for _ in 0..ROUNDS {
        let clock = AtomicUsize::new(1);
        let ends: Vec<_> = (0..nodes).map(|_| AtomicUsize::new(0)).collect();
        jobs.run_graph(&mut graph, |node| {
            for &(before, _) in edges.iter().filter(|edge| edge.1 as usize == node) {
                assert_ne!(ends[before as usize].load(Ordering::Relaxed), 0);
            }
            let end = clock.fetch_add(1, Ordering::Relaxed);
            assert_eq!(ends[node].swap(end, Ordering::Relaxed), 0);
        });
        assert_eq!(clock.into_inner(), nodes + 1);
    }
}

#[test]
#[cfg_attr(miri, ignore)]
fn a_wide_graph_overflows_the_queue_safely() {
    let jobs = pool(3);
    let mut graph = JobGraph::new(500, &(1..500).map(|node| (0, node)).collect::<Vec<_>>()).unwrap();
    let visits = AtomicUsize::new(0);
    jobs.run_graph(&mut graph, |_| {
        visits.fetch_add(1, Ordering::Relaxed);
    });
    assert_eq!(visits.into_inner(), 500);
}

#[test]
fn bad_graphs_are_rejected() {
    assert!(matches!(
        JobGraph::new(3, &[(0, 1), (1, 2), (2, 0)]),
        Err(JobsError::Cycle)
    ));
    assert!(matches!(
        JobGraph::new(2, &[(0, 2)]),
        Err(JobsError::UnknownNode(2))
    ));
}

#[test]
fn panics_reach_the_caller_and_the_pool_survives() {
    let jobs = pool(4);
    let failed = catch_unwind(AssertUnwindSafe(|| {
        jobs.for_each_range(64, 1, |range| assert_ne!(range.start, 40));
    }));
    assert!(failed.is_err());
    let mut graph = JobGraph::new(9, &[(0, 1)]).unwrap();
    let failed = catch_unwind(AssertUnwindSafe(|| {
        jobs.run_graph(&mut graph, |node| assert_ne!(node, 4));
    }));
    assert!(failed.is_err());
    every_guest_finishes(&jobs);
}

fn every_guest_finishes(jobs: &Jobs) {
    let total = AtomicUsize::new(0);
    thread::scope(|scope| {
        for _ in 0..5 {
            scope.spawn(|| {
                let mut graph = JobGraph::new(12, &[(0, 5), (0, 6), (0, 7), (5, 11)]).unwrap();
                for _ in 0..ROUNDS {
                    jobs.run_graph(&mut graph, |_| {
                        jobs.for_each_range(4, 1, |range| {
                            total.fetch_add(range.len(), Ordering::Relaxed);
                        });
                    });
                }
            });
        }
    });
    assert_eq!(total.into_inner(), 5 * 12 * 4 * ROUNDS);
}

#[test]
fn sleeping_workers_wake_up() {
    let jobs = pool(4);
    for _ in 0..5 {
        thread::sleep(Duration::from_millis(5));
        let total = AtomicUsize::new(0);
        jobs.for_each_range(16, 1, |range| {
            thread::sleep(Duration::from_micros(200));
            total.fetch_add(range.len(), Ordering::Relaxed);
        });
        assert_eq!(total.into_inner(), 16);
    }
}
