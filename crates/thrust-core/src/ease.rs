use std::ops::{Div, Sub};

pub trait Ease: Copy + Sub<Output = Self> + Div<Output = Self> {
    #[must_use]
    fn eased(self) -> Self;

    #[must_use]
    fn eased_between(self, from: Self, to: Self) -> Self {
        ((self - from) / (to - from)).eased()
    }
}

impl Ease for f32 {
    fn eased(self) -> Self {
        let share = self.clamp(0.0, 1.0);
        share * share * (3.0 - 2.0 * share)
    }
}

impl Ease for f64 {
    fn eased(self) -> Self {
        let share = self.clamp(0.0, 1.0);
        share * share * (3.0 - 2.0 * share)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easing_starts_and_ends_flat_in_both_directions() {
        assert_eq!(
            [-1.0, 0.0, 0.5, 1.0, 2.0].map(f32::eased),
            [0.0, 0.0, 0.5, 1.0, 1.0]
        );
        assert_eq!(
            [2.0, 3.0, 4.0].map(|value: f64| value.eased_between(2.0, 4.0)),
            [0.0, 0.5, 1.0]
        );
        assert_eq!(
            [2.0, 3.0, 4.0].map(|value: f64| value.eased_between(4.0, 2.0)),
            [1.0, 0.5, 0.0]
        );
    }
}
