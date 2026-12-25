use std::sync::atomic::{AtomicU32, Ordering};

#[derive(Default)]
pub struct PipelineProgress {
    done: AtomicU32,
    total: AtomicU32,
}

impl PipelineProgress {
    pub fn counts(&self) -> [u32; 2] {
        let done = self.done.load(Ordering::Acquire);
        [done, self.total.load(Ordering::Relaxed)]
    }

    pub(crate) fn expect(&self, count: usize) {
        self.total.fetch_add(count as u32, Ordering::Relaxed);
    }

    pub(crate) fn finish_one(&self) {
        self.done.fetch_add(1, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn done_never_passes_total() {
        let progress = PipelineProgress::default();
        assert_eq!(progress.counts(), [0, 0]);
        progress.expect(2);
        progress.finish_one();
        assert_eq!(progress.counts(), [1, 2]);
        progress.expect(1);
        progress.finish_one();
        progress.finish_one();
        assert_eq!(progress.counts(), [3, 3]);
    }
}
