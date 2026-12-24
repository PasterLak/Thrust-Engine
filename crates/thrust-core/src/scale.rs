#[derive(Clone, Copy, Debug)]
pub struct ScaleLimits {
    pub lowest: f32,
    pub highest: f32,
    pub first: f32,
    pub step: f32,
    pub budget: f32,
}

pub struct ScaleController {
    limits: ScaleLimits,
    scale: f32,
    average: f32,
    settle: u32,
    patience: u32,
}

const SETTLE: u32 = 30;
const FIRST_PATIENCE: u32 = 120;
const LAST_PATIENCE: u32 = 3840;
const BLEND: f32 = 0.08;
const HEADROOM: f32 = 0.9;

impl ScaleController {
    pub fn new(limits: ScaleLimits) -> Self {
        Self {
            limits,
            scale: limits.first,
            average: 0.0,
            settle: 0,
            patience: FIRST_PATIENCE,
        }
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub fn average(&self) -> f32 {
        self.average
    }

    pub fn record(&mut self, milliseconds: f32) -> bool {
        self.average += (milliseconds - self.average) * if self.settle == 0 { 1.0 } else { BLEND };
        self.settle += 1;
        if self.settle < SETTLE {
            return false;
        }
        let before = self.scale;
        let ScaleLimits {
            lowest,
            highest,
            first: _,
            step,
            budget,
        } = self.limits;
        if self.average > budget {
            self.scale = (self.scale - step).max(lowest);
            if self.scale < before {
                self.patience = (self.patience * 2).min(LAST_PATIENCE);
            }
        } else if self.settle >= self.patience {
            let larger = (self.scale + step).min(highest);
            if self.average * (larger / self.scale).powi(2) < budget * HEADROOM {
                self.scale = larger;
            }
        }
        let changed = self.scale != before;
        if changed {
            self.settle = 0;
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: ScaleLimits = ScaleLimits {
        lowest: 0.5,
        highest: 1.0,
        first: 1.0,
        step: 0.1,
        budget: 14.0,
    };

    fn run(full_cost: f32, frames: u32) -> (f32, u32) {
        let mut control = ScaleController::new(LIMITS);
        let mut changes = 0;
        for _ in 0..frames {
            let cost = full_cost * control.scale().powi(2);
            changes += u32::from(control.record(cost));
        }
        (control.scale(), changes)
    }

    #[test]
    fn scale_settles_below_the_budget_without_swinging() {
        let (scale, changes) = run(25.0, 6000);
        assert!(25.0 * scale * scale <= 14.0 && scale > 0.6, "{scale}");
        assert!(changes <= 4, "{changes}");
        assert_eq!(run(8.0, 600), (1.0, 0));
        assert!((run(200.0, 2000).0 - 0.5).abs() < 1e-6);
    }

    #[test]
    fn scale_returns_after_a_heavy_moment() {
        let mut control = ScaleController::new(LIMITS);
        for _ in 0..200 {
            control.record(20.0);
        }
        assert!(control.scale() < 0.7);
        for _ in 0..20000 {
            control.record(5.0 * control.scale().powi(2));
        }
        assert!((control.scale() - 1.0).abs() < 1e-6);
    }
}
