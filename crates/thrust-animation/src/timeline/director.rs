use super::Timeline;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Beat {
    Mark(u32),
    Sound { sound: usize, start: f32 },
    Silence,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Director {
    time: f64,
    begun: bool,
    pub speed: f32,
    pub playing: bool,
}

impl Default for Director {
    fn default() -> Self {
        Self {
            time: 0.0,
            begun: false,
            speed: 1.0,
            playing: true,
        }
    }
}

impl Director {
    pub fn time(&self) -> f32 {
        self.time as f32
    }

    pub fn seek(&mut self, timeline: &Timeline, time: f32, mut beat: impl FnMut(Beat)) {
        self.time = f64::from(time.clamp(0.0, timeline.seconds));
        self.begun = true;
        beat(Beat::Silence);
        self.resound(timeline, &mut beat);
    }

    pub fn pause(&mut self, timeline: &Timeline, paused: bool, mut beat: impl FnMut(Beat)) {
        if self.playing != paused {
            return;
        }
        self.playing = !paused;
        if paused {
            beat(Beat::Silence);
        } else {
            self.resound(timeline, &mut beat);
        }
    }

    fn resound(&self, timeline: &Timeline, beat: &mut impl FnMut(Beat)) {
        let time = self.time();
        for noise in &timeline.noises {
            if self.playing && noise.from < time && time < noise.from + noise.seconds {
                beat(Beat::Sound {
                    sound: noise.sound,
                    start: time - noise.from,
                });
            }
        }
    }

    pub fn advance(&mut self, timeline: &Timeline, delta: f32, mut beat: impl FnMut(Beat)) -> f32 {
        let end = f64::from(timeline.seconds);
        if !self.playing || (self.begun && self.time >= end) {
            return self.time();
        }
        let from = self.time;
        self.time = (from + f64::from(delta.max(0.0)) * f64::from(self.speed.max(0.0))).min(end);
        self.begun = true;
        let last = self.time >= end;
        let passed = |time: f32| {
            let time = f64::from(time);
            time >= from && (time < self.time || (last && time <= end))
        };
        let next = |after: Option<(f32, usize)>| {
            let marks = timeline.marks.iter().map(|mark| mark.time);
            let noises = timeline.noises.iter().map(|noise| noise.from);
            let all = marks.chain(noises).enumerate().map(|(index, time)| (time, index));
            all.filter(|(time, _)| passed(*time))
                .filter(|place| after.is_none_or(|after| *place > after))
                .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
        };
        let mut done = None;
        while let Some(place) = next(done) {
            match place.1.checked_sub(timeline.marks.len()) {
                None => beat(Beat::Mark(timeline.marks[place.1].name)),
                Some(noise) => beat(Beat::Sound {
                    sound: timeline.noises[noise].sound,
                    start: (self.time - f64::from(place.0)) as f32,
                }),
            }
            done = Some(place);
        }
        if last {
            beat(Beat::End);
        }
        self.time()
    }
}
