use ash::vk;
use std::sync::atomic::{AtomicU32, Ordering};

#[derive(Default)]
pub struct PipelineProgress {
    done: AtomicU32,
    total: AtomicU32,
    compiled: AtomicU32,
}

impl PipelineProgress {
    pub fn counts(&self) -> [u32; 2] {
        let done = self.done.load(Ordering::Acquire);
        [done, self.total.load(Ordering::Relaxed)]
    }

    pub fn compiled(&self) -> u32 {
        self.compiled.load(Ordering::Relaxed)
    }

    pub(crate) fn note(&self, feedback: vk::PipelineCreationFeedback) {
        let kept = vk::PipelineCreationFeedbackFlags::VALID
            | vk::PipelineCreationFeedbackFlags::APPLICATION_PIPELINE_CACHE_HIT;
        self.compiled
            .fetch_add(u32::from(!feedback.flags.contains(kept)), Ordering::Relaxed);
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

    #[test]
    fn only_a_hit_in_the_own_cache_counts_as_kept() {
        use vk::PipelineCreationFeedbackFlags as Flags;
        let progress = PipelineProgress::default();
        let hit = Flags::VALID | Flags::APPLICATION_PIPELINE_CACHE_HIT;
        for flags in [hit, Flags::VALID, Flags::empty()] {
            progress.note(vk::PipelineCreationFeedback::default().flags(flags));
        }
        assert_eq!(progress.compiled(), 2);
    }
}
