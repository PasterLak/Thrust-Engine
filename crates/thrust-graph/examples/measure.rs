use std::time::Instant;
use thrust_core::Result;
use thrust_gpu::{Resource, Usage};
use thrust_graph::Graph;

const PASSES: u32 = 50;
const FRAMES: usize = 20_000;
const POOL: [Resource; 3] = [Resource::Scene, Resource::Shapes, Resource::Vertices];

fn declare(graph: &mut Graph<u32>) {
    graph.begin();
    for index in 0..PASSES {
        let place = index as usize % POOL.len();
        let others = [POOL[(place + 1) % 3], POOL[(place + 2) % 3]];
        graph
            .pass("work", index)
            .reads(Usage::Compute, &others)
            .writes(Usage::Compute, &[POOL[place]]);
    }
}

fn main() -> Result<()> {
    let mut graph = Graph::default();
    let mut times = Vec::with_capacity(FRAMES);
    for _ in 0..FRAMES {
        let start = Instant::now();
        declare(&mut graph);
        graph.compile()?;
        times.push(start.elapsed().as_secs_f64() * 1e6);
    }
    let first = times[0];
    times.sort_unstable_by(f64::total_cmp);
    println!("{PASSES} passes, first frame {first:.1} us");
    println!(
        "{PASSES} passes, cached median {:.2} us, p99 {:.2} us",
        times[FRAMES / 2],
        times[FRAMES * 99 / 100]
    );
    Ok(())
}
