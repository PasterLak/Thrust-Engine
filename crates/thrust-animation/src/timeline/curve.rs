use thrust_core::math::{Quat, Vec3};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ease {
    Hold,
    Linear,
    #[default]
    Smooth,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key<T> {
    pub time: f32,
    pub value: T,
    pub ease: Ease,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Curve<T> {
    keys: Vec<Key<T>>,
}

pub trait Mixed: Copy {
    fn mix(self, other: Self, share: f32) -> Self;
    fn bend(keys: [Self; 4], times: [f32; 4], share: f32) -> Self;
}

fn hermite(share: f32) -> [f32; 4] {
    let (two, three) = (share * share, share * share * share);
    [
        2.0 * three - 3.0 * two + 1.0,
        three - 2.0 * two + share,
        3.0 * two - 2.0 * three,
        three - two,
    ]
}

fn slope(before: f32, here: f32, after: f32, [first, middle, last]: [f32; 3]) -> f32 {
    let (left, right) = (middle - first, last - middle);
    if left <= 0.0 || right <= 0.0 {
        return 0.0;
    }
    let (came, goes) = ((here - before) / left, (after - here) / right);
    (came * right + goes * left) / (left + right)
}

impl Mixed for f32 {
    fn mix(self, other: Self, share: f32) -> Self {
        self + (other - self) * share
    }

    fn bend(keys: [Self; 4], times: [f32; 4], share: f32) -> Self {
        let [before, from, to, after] = keys;
        let span = times[2] - times[1];
        let start = slope(before, from, to, [times[0], times[1], times[2]]);
        let end = slope(from, to, after, [times[1], times[2], times[3]]);
        let [a, b, c, d] = hermite(share);
        from * a + start * span * b + to * c + end * span * d
    }
}

impl Mixed for Vec3 {
    fn mix(self, other: Self, share: f32) -> Self {
        self.lerp(other, share)
    }

    fn bend(keys: [Self; 4], times: [f32; 4], share: f32) -> Self {
        Self::from_array(std::array::from_fn(|axis| {
            f32::bend(keys.map(|key| key[axis]), times, share)
        }))
    }
}

impl Mixed for Quat {
    fn mix(self, other: Self, share: f32) -> Self {
        self.slerp(other, share)
    }

    fn bend(keys: [Self; 4], times: [f32; 4], share: f32) -> Self {
        let base = keys[1];
        let near = keys.map(|key| if key.dot(base) < 0.0 { -key } else { key });
        let parts = near.map(|key| key.to_array());
        let part = |axis: usize| f32::bend(parts.map(|part| part[axis]), times, share);
        Self::from_xyzw(part(0), part(1), part(2), part(3)).normalize()
    }
}

impl<T: Mixed> Curve<T> {
    pub fn new(mut keys: Vec<Key<T>>) -> Self {
        assert!(!keys.is_empty(), "a curve needs a key");
        keys.sort_by(|a, b| a.time.total_cmp(&b.time));
        Self { keys }
    }

    pub fn still(value: T) -> Self {
        Self::through(&[(0.0, value)])
    }

    pub fn through(points: &[(f32, T)]) -> Self {
        let key = |(time, value): &(f32, T)| Key {
            time: *time,
            value: *value,
            ease: Ease::Smooth,
        };
        Self::new(points.iter().map(key).collect())
    }

    pub fn at(&self, time: f32) -> T {
        let next = self.keys.partition_point(|key| key.time <= time);
        if next == 0 {
            return self.keys[0].value;
        }
        let from = self.keys[next - 1];
        let Some(to) = self.keys.get(next) else {
            return from.value;
        };
        let share = (time - from.time) / (to.time - from.time);
        match from.ease {
            Ease::Hold => from.value,
            Ease::Linear => from.value.mix(to.value, share),
            Ease::Smooth => {
                let near = [
                    next.saturating_sub(2),
                    next - 1,
                    next,
                    (next + 1).min(self.keys.len() - 1),
                ];
                let keys = near.map(|index| self.keys[index]);
                T::bend(keys.map(|key| key.value), keys.map(|key| key.time), share)
            }
        }
    }
}
