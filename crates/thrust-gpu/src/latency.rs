use std::time::{Duration, Instant};

const SAMPLES: usize = 8;
const INTERVALS: usize = 64;
const PROBE: u32 = 256;
const PROBES: u32 = 2;
const MARGIN: Duration = Duration::from_micros(400);
const LEAST_MARGIN: f32 = 0.0008;
const MOST_MARGIN: f32 = 0.006;
const LONGEST_WAIT: Duration = Duration::from_millis(100);
const WAKE_EARLY: Duration = Duration::from_micros(700);
pub(crate) const SLOWEST: f32 = 1.0 / 40.0;
const FAST_ENOUGH: f32 = 1.0 / 45.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum LowLatency {
    #[default]
    Off,
    On,
    Boost,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Latency {
    pub mode: LowLatency,
    pub frame_limit: Option<f32>,
    pub vendor: bool,
}

impl Default for Latency {
    fn default() -> Self {
        Self {
            mode: LowLatency::Off,
            frame_limit: None,
            vendor: true,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PresentRecord {
    pub input: Instant,
    pub shown: Instant,
    pub generated: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct Shown {
    pub id: u64,
    pub at: Instant,
    pub refresh: Option<f32>,
    pub interval: f32,
}

#[derive(Default)]
struct Recent {
    values: [f32; SAMPLES],
    count: usize,
}

impl Recent {
    fn push(&mut self, value: f32) {
        self.values[self.count % SAMPLES] = value;
        self.count += 1;
    }

    fn known(&self) -> &[f32] {
        &self.values[..self.count.min(SAMPLES)]
    }

    fn longest(&self) -> f32 {
        self.known().iter().copied().fold(0.0, f32::max)
    }

    fn mean(&self) -> f32 {
        self.known().iter().sum::<f32>() / self.known().len().max(1) as f32
    }
}

pub(crate) struct Intervals {
    values: [f32; INTERVALS],
    count: usize,
    kept: Option<f32>,
}

impl Default for Intervals {
    fn default() -> Self {
        Self {
            values: [f32::MAX; INTERVALS],
            count: 0,
            kept: None,
        }
    }
}

impl Intervals {
    pub fn push(&mut self, value: f32) {
        self.values[self.count % INTERVALS] = value;
        self.count += 1;
        if self.count >= SAMPLES {
            let found = self.second_least();
            self.kept = Some(match self.kept {
                Some(kept) if found > kept * 1.2 => kept,
                _ => found,
            });
        }
    }

    pub fn refresh(&self) -> Option<f32> {
        self.kept
    }

    fn second_least(&self) -> f32 {
        let mut least = [f32::MAX; 2];
        for value in self.values {
            if value < least[0] {
                least = [value, least[0]];
            } else if value < least[1] {
                least[1] = value;
            }
        }
        least[1]
    }
}

pub(crate) struct Planner {
    input: Instant,
    blocked: Duration,
    submitted: Instant,
    end: Instant,
    cpu: Recent,
    gpu: Recent,
    interval: f32,
    margin: f32,
    seen: u64,
    frames: u32,
    generating: bool,
}

impl Planner {
    pub fn new(now: Instant) -> Self {
        Self {
            input: now,
            blocked: Duration::ZERO,
            submitted: now,
            end: now,
            cpu: Recent::default(),
            gpu: Recent::default(),
            interval: 0.0,
            margin: 0.002,
            seen: 0,
            frames: 0,
            generating: false,
        }
    }

    pub fn input(&self) -> Instant {
        self.input
    }

    pub fn interval(&self) -> f32 {
        self.interval
    }

    pub fn read_input(&mut self, now: Instant) {
        self.input = now;
        self.blocked = Duration::ZERO;
    }

    pub fn note_blocked(&mut self, time: Duration) {
        self.blocked += time;
    }

    pub fn note_gpu(&mut self, seconds: f32) {
        self.gpu.push(seconds);
    }

    pub fn note_submit(&mut self, now: Instant) {
        let busy = now.duration_since(self.input).saturating_sub(self.blocked);
        self.cpu.push(busy.as_secs_f32());
        let step = now.duration_since(self.submitted).as_secs_f32().min(0.25);
        self.interval = if self.interval == 0.0 {
            step
        } else {
            self.interval + (step - self.interval) * 0.1
        };
        self.submitted = now;
        self.frames = self.frames.wrapping_add(1);
    }

    pub fn may_generate(&mut self) -> bool {
        let limit = if self.generating { SLOWEST } else { FAST_ENOUGH };
        self.generating = self.interval > 0.0 && self.interval < limit;
        self.generating
    }

    pub fn limit(&self, frames: Option<f32>) -> Option<Instant> {
        let frames = frames.filter(|frames| *frames >= 1.0)?;
        Some(self.input + Duration::from_secs_f32(1.0 / frames))
    }

    pub fn after_gpu(&mut self, earlier_done: Instant, waited: bool) -> Instant {
        let free = if waited {
            earlier_done
        } else {
            self.end.min(earlier_done)
        };
        self.end = free.max(self.submitted) + Duration::from_secs_f32(self.gpu.mean());
        self.end
            .checked_sub(Duration::from_secs_f32(self.cpu.longest()) + MARGIN)
            .unwrap_or(self.input)
    }

    pub fn after_refresh(&mut self, shown: Shown, last: u64) -> Option<Instant> {
        let refresh = shown.refresh?;
        if shown.id != self.seen {
            self.seen = shown.id;
            let missed = shown.interval > refresh * 1.5;
            self.margin = if missed {
                self.margin + 0.0005
            } else {
                self.margin - 0.00001
            }
            .clamp(LEAST_MARGIN, MOST_MARGIN.min(refresh * 0.4));
        }
        if self.frames % PROBE < PROBES {
            return None;
        }
        let ahead = last.saturating_sub(shown.id).min(4) as f32 + 1.0;
        let work = self.cpu.longest() + self.gpu.longest() + self.margin;
        Some(shown.at + Duration::from_secs_f32((ahead * refresh - work).max(0.0)))
    }
}

pub(crate) fn sleep_until(target: Instant) {
    let left = target.saturating_duration_since(Instant::now()).min(LONGEST_WAIT);
    let target = Instant::now() + left;
    if left > WAKE_EARLY {
        std::thread::sleep(left - WAKE_EARLY);
    }
    while Instant::now() < target {
        std::thread::yield_now();
    }
}

pub(crate) struct Slots {
    real: Instant,
}

impl Slots {
    pub fn new(now: Instant) -> Self {
        Self { real: now }
    }

    pub fn next(&mut self, done: Instant, interval: f32, generated: bool) -> [Instant; 2] {
        let half = Duration::from_secs_f32(interval * 0.5);
        let spaced = self.real + half.mul_f32(0.95);
        let first = done.max(spaced.min(done + half.mul_f32(0.5)));
        self.real = if generated { first + half } else { first };
        [first, self.real]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    fn planner(start: Instant, cpu: u32, gpu: u32) -> Planner {
        let mut planner = Planner::new(start);
        planner.note_gpu(gpu as f32 / 1000.0);
        planner.note_submit(start + MS * cpu);
        planner
    }

    fn near(a: Instant, b: Instant) -> bool {
        a.max(b).duration_since(a.min(b)) < Duration::from_micros(50)
    }

    #[test]
    fn a_busy_gpu_delays_input_until_the_commands_fit() {
        let start = Instant::now();
        let mut planner = planner(start, 2, 10);
        let target = planner.after_gpu(start + MS * 8, true);
        assert!(near(target, start + MS * 16 - MARGIN));
    }

    #[test]
    fn a_busy_processor_never_waits() {
        let start = Instant::now();
        let mut planner = planner(start, 12, 3);
        let now = start + MS * 12;
        assert!(planner.after_gpu(now, false) <= now);
    }

    #[test]
    fn input_waits_for_the_next_refresh() {
        let start = Instant::now();
        let mut planner = planner(start, 2, 3);
        let shown = Shown {
            id: 5,
            at: start,
            refresh: Some(0.016),
            interval: 0.016,
        };
        assert!(planner.after_refresh(shown, 6).is_none());
        planner.frames = PROBES;
        let target = planner.after_refresh(shown, 6).unwrap();
        assert!(near(
            target,
            start + MS * 32 - MS * 5 - Duration::from_secs_f32(planner.margin)
        ));
    }

    #[test]
    fn missed_refreshes_do_not_lengthen_the_measured_one() {
        let mut intervals = Intervals::default();
        assert!(intervals.refresh().is_none());
        for index in 0..INTERVALS {
            intervals.push(if index % 20 == 0 { 0.016 } else { 0.032 });
        }
        for _ in 0..INTERVALS * 3 {
            intervals.push(0.032);
        }
        assert_eq!(intervals.refresh(), Some(0.016));
    }

    #[test]
    fn generated_pictures_lie_in_the_middle() {
        let start = Instant::now();
        let mut slots = Slots::new(start);
        for frame in 1..50 {
            let jitter = MS * (frame % 3);
            let done = start + MS * 20 * frame + jitter;
            let [first, second] = slots.next(done, 0.02, true);
            assert!(near(second, first + MS * 10));
            assert!(first >= done && first <= done + MS * 5);
        }
    }

    #[test]
    fn slow_frames_stop_generation_until_they_are_clearly_faster() {
        let start = Instant::now();
        let mut planner = Planner::new(start);
        let mut now = start;
        let mut run = |planner: &mut Planner, step: Duration| {
            for _ in 0..200 {
                now += step;
                planner.note_submit(now);
            }
            planner.may_generate()
        };
        assert!(run(&mut planner, MS * 16));
        assert!(!run(&mut planner, MS * 30));
        assert!(!run(&mut planner, MS * 24));
        assert!(run(&mut planner, MS * 20));
    }
}
