use crate::{allocations, live_bytes, peak_bytes, restart_peak};
use std::time::{Duration, Instant};

const SAMPLE: Duration = Duration::from_millis(2);
const WHOLE: Duration = Duration::from_millis(300);
const MOST: usize = 100;
const FEWEST: usize = 5;

#[derive(Debug)]
struct Cost {
    seconds: f64,
    allocations: f64,
    bytes: usize,
}

impl Cost {
    fn nothing() -> Self {
        Self {
            seconds: f64::MAX,
            allocations: f64::MAX,
            bytes: 0,
        }
    }

    fn with(self, seconds: f64, allocations: f64, bytes: usize) -> Self {
        Self {
            seconds: self.seconds.min(seconds),
            allocations: self.allocations.min(allocations),
            bytes: self.bytes.max(bytes),
        }
    }

    fn tell(&self, name: &str) {
        let nanoseconds = self.seconds * 1e9;
        println!(
            "\nbench\t{name}\t{nanoseconds:.2}\t{:.3}\t{}",
            self.allocations, self.bytes
        );
    }
}

fn is_enough(taken: usize, begun: Instant) -> bool {
    taken >= MOST || taken >= FEWEST && begun.elapsed() >= WHOLE
}

fn repeated(work: &mut dyn FnMut()) -> Cost {
    let mut calls = 1_usize;
    loop {
        let start = Instant::now();
        (0..calls).for_each(|_| work());
        if start.elapsed() >= SAMPLE || calls >= 1 << 24 {
            break;
        }
        calls *= 2;
    }
    let (begun, mut taken, mut cost) = (Instant::now(), 0, Cost::nothing());
    while !is_enough(taken, begun) {
        restart_peak();
        let (live, made, start) = (live_bytes(), allocations(), Instant::now());
        (0..calls).for_each(|_| work());
        let seconds = start.elapsed().as_secs_f64() / calls as f64;
        let made = (allocations() - made) as f64 / calls as f64;
        cost = cost.with(seconds, made, peak_bytes().saturating_sub(live));
        taken += 1;
    }
    cost
}

fn fresh<T>(make: &mut dyn FnMut() -> T, work: &mut dyn FnMut(&mut T)) -> Cost {
    let (begun, mut taken, mut cost) = (Instant::now(), 0, Cost::nothing());
    while !is_enough(taken, begun) {
        restart_peak();
        let live = live_bytes();
        let mut state = make();
        let (made, start) = (allocations(), Instant::now());
        work(&mut state);
        let seconds = start.elapsed().as_secs_f64();
        cost = cost.with(
            seconds,
            (allocations() - made) as f64,
            peak_bytes().saturating_sub(live),
        );
        taken += 1;
    }
    cost
}

pub fn bench(name: &str, mut work: impl FnMut()) {
    repeated(&mut work).tell(name);
}

pub fn bench_fresh<T>(name: &str, mut make: impl FnMut() -> T, mut work: impl FnMut(&mut T)) {
    fresh(&mut make, &mut work).tell(name);
}

#[test]
#[ignore = "benchmark"]
fn bench_the_machine() {
    let mut places: Vec<f32> = (0..4096).map(|index| index as f32 * 0.37).collect();
    bench("machine", || {
        for index in 0..places.len() {
            let other = places[(index * 37 + 11) % places.len()];
            places[index] = (places[index] * 0.5 + other.sqrt()).abs();
        }
        std::hint::black_box(&mut places);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_memory_and_allocations_are_found() {
        let cost = fresh(&mut || vec![1_u8; 1 << 20], &mut |bytes| {
            bytes.extend(std::hint::black_box([2; 1 << 16]));
        });
        assert!(cost.bytes >= 3 << 20, "{cost:?}");
        assert!(cost.allocations >= 1.0 && cost.seconds < 1.0, "{cost:?}");
        let spin = |count: u64| {
            repeated(&mut || {
                std::hint::black_box((0..count).fold(1_u64, |sum, step| std::hint::black_box(sum ^ step)));
            })
        };
        assert!(spin(20_000).seconds > spin(2_000).seconds * 3.0);
    }
}
