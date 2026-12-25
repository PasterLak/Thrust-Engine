use crate::space::tape::curve;

#[derive(Clone, Copy, Default)]
pub struct Pace {
    tail: [f32; 4],
    share: f32,
}

impl Pace {
    pub fn give(&mut self, sample: f32) {
        self.tail.rotate_left(1);
        self.tail[3] = sample;
        self.share -= 1.0;
    }

    pub fn hungry(&self) -> bool {
        self.share >= 1.0
    }

    pub fn take(&mut self, step: f32) -> f32 {
        let sample = curve(&self.tail, self.share);
        self.share += step;
        sample
    }
}
