use super::Renderer;
use super::eyes::Moment;
use crate::targets::SKY_ROWS;

const SLOTS: u32 = 16;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(super) struct SkyPace {
    pub turn: u32,
    pub first: u32,
    pub rows: u32,
    pub time: f32,
    pub finished: bool,
    carried: f32,
}

impl SkyPace {
    pub fn follow(&mut self, index: u32, time: f32, delta: f32, rows: u32) {
        *self = Self {
            turn: index,
            first: 0,
            rows,
            time: time - (index % SLOTS) as f32 * delta,
            finished: true,
            carried: 0.0,
        };
    }

    pub fn halve(&mut self, index: u32, time: f32, delta: f32, rows: u32) {
        self.follow(index / 2, time, delta * 2.0, rows / 2);
        self.first = (index & 1) * self.rows;
    }

    pub fn advance(&mut self, time: f32, turns: f32, rows: u32) {
        if self.finished {
            self.turn = self.turn.wrapping_add(1);
            self.first = 0;
        } else {
            self.first += self.rows;
        }
        if self.turn.is_multiple_of(SLOTS) && self.first == 0 {
            self.time = time;
        }
        let due = self.carried + turns.max(0.0) * rows as f32;
        self.rows = (due as u32).min(rows - self.first);
        self.carried = (due - self.rows as f32).min(rows as f32);
        self.finished = self.first + self.rows == rows;
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(super) struct SeaPace {
    pub due: bool,
    pub elapsed: f32,
    waited: f32,
    budget: f32,
}

impl SeaPace {
    pub fn advance(&mut self, delta: f32, rate: Option<f32>) {
        self.waited += delta.max(0.0);
        self.budget += rate.map_or(1.0, |rate| delta.max(0.0) * rate);
        self.due = self.budget >= 1.0;
        if self.due {
            self.budget = (self.budget - 1.0).min(1.0);
            self.elapsed = self.waited;
            self.waited = 0.0;
        }
    }
}

impl Renderer {
    pub(super) fn pace_sea(&mut self, moment: &Moment) {
        let fresh = moment.reset || self.restart || self.previous.is_none();
        let rate = self.settings.sea_rate.filter(|_| !fresh);
        self.sea_pace.advance(moment.delta, rate);
    }

    pub(super) fn pace_sky(&mut self, moment: &Moment) {
        let earlier = self.previous.as_ref().map(|frame| frame.time);
        let steady = !moment.reset && !self.restart;
        match self.settings.sky_rate.zip(earlier).filter(|_| steady) {
            Some((rate, earlier)) => {
                let turns = (moment.time - earlier) * rate;
                self.sky_pace.advance(moment.time, turns, SKY_ROWS);
            }
            None if self.headset && steady && self.previous.is_some() => {
                self.sky_pace
                    .halve(self.index, moment.time, moment.delta, SKY_ROWS);
            }
            None => self
                .sky_pace
                .follow(self.index, moment.time, moment.delta, SKY_ROWS),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(frames: u32, delta: f32) -> (u32, u32) {
        let mut pace = SkyPace::default();
        pace.follow(0, 0.0, delta, 48);
        let mut next = 0;
        let mut finished = 0;
        for frame in 1..=frames {
            pace.advance(frame as f32 * delta, delta * 60.0, 48);
            assert_eq!(pace.first, next);
            next = if pace.finished { 0 } else { pace.first + pace.rows };
            finished += u32::from(pace.finished);
        }
        (pace.turn, finished)
    }

    #[test]
    fn fast_frames_share_one_turn() {
        let (turn, finished) = count(480, 1.0 / 480.0);
        assert!((58..=61).contains(&turn), "{turn}");
        assert!((58..=61).contains(&finished), "{finished}");
    }

    #[test]
    fn the_sea_keeps_its_rate_and_loses_no_time() {
        let mut pace = SeaPace::default();
        let (mut turns, mut total) = (0, 0.0);
        for _ in 0..480 {
            pace.advance(1.0 / 240.0, Some(60.0));
            turns += u32::from(pace.due);
            total += if pace.due { pace.elapsed } else { 0.0 };
        }
        assert!((118..=121).contains(&turns), "{turns}");
        assert!((total - 2.0).abs() < 0.03, "{total}");
        for _ in 0..3 {
            pace.advance(0.001, None);
            assert!(pace.due);
        }
    }

    #[test]
    fn slow_frames_finish_a_turn_each() {
        assert_eq!(count(30, 1.0 / 30.0), (30, 30));
    }
}
