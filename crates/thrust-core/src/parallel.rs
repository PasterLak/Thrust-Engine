use crate::{Error, Result};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

const RESERVED_THREADS: usize = 4;
const MAX_WORKERS: usize = 12;

fn worker_count() -> usize {
    if cfg!(target_family = "wasm") {
        return 0;
    }
    let threads = thread::available_parallelism().map_or(RESERVED_THREADS, usize::from);
    threads.saturating_sub(RESERVED_THREADS).clamp(1, MAX_WORKERS)
}

pub fn fill_rows<T: Send>(values: &mut [T], columns: usize, value: impl Fn(usize, usize) -> T + Sync) {
    let rows = Mutex::new(values.chunks_mut(columns).enumerate());
    let run = || {
        while let Some((row, line)) = rows.lock().ok().and_then(|mut rows| rows.next()) {
            for (column, slot) in line.iter_mut().enumerate() {
                *slot = value(column, row);
            }
        }
    };
    let workers = worker_count();
    if workers == 0 {
        return run();
    }
    thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(run);
        }
    });
}

pub fn map<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> Result<R> + Sync) -> Result<Vec<R>> {
    if worker_count() == 0 {
        return items.iter().map(work).collect();
    }
    let workers = worker_count().min(items.len());
    let next = AtomicUsize::new(0);
    let run = || {
        let mut done = Vec::new();
        while let Some((index, item)) = {
            let index = next.fetch_add(1, Ordering::Relaxed);
            items.get(index).map(|item| (index, item))
        } {
            done.push((index, work(item)));
        }
        done
    };
    let mut results: Vec<(usize, Result<R>)> = thread::scope(|scope| {
        let handles: Vec<_> = (0..workers).map(|_| scope.spawn(run)).collect();
        handles
            .into_iter()
            .filter_map(|handle| handle.join().ok())
            .flatten()
            .collect()
    });
    if results.len() != items.len() {
        return Err(Error::new("core.thread", "a worker thread failed"));
    }
    results.sort_unstable_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_cell_is_filled_from_its_place() {
        let mut cells = vec![0; 7 * 9 + 3];
        fill_rows(&mut cells, 7, |column, row| row * 7 + column);
        assert!(cells.iter().enumerate().all(|(index, cell)| index == *cell));
    }

    #[test]
    fn results_keep_the_order_and_the_first_error_wins() {
        let items: Vec<u32> = (0..500).collect();
        let doubled = map(&items, |item| Ok(item * 2)).unwrap_or_default();
        assert_eq!(doubled, items.iter().map(|item| item * 2).collect::<Vec<_>>());
        let failed = map(&items, |item| {
            if *item < 7 {
                Ok(())
            } else {
                Err(Error::new("test", item))
            }
        });
        assert_eq!(failed.map_err(|error| error.message), Err("7".into()));
    }
}
