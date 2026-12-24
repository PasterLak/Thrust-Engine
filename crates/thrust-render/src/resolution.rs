pub(crate) struct ResolutionScaler {
    scale: f32,
    target: f32,
    fixed: bool,
    smoothed: f32,
    cooldown: u32,
}

const MINIMUM: f32 = 0.42;
const SETTLE_FRAMES: u32 = 12;

impl ResolutionScaler {
    pub fn new(target: f32, fixed: Option<f32>) -> Self {
        let scale = fixed.unwrap_or(0.67).clamp(MINIMUM, 1.0);
        Self {
            scale,
            target,
            fixed: fixed.is_some(),
            smoothed: 0.0,
            cooldown: SETTLE_FRAMES,
        }
    }

    pub fn set_fixed(&mut self, fixed: Option<f32>) {
        self.fixed = fixed.is_some();
        self.scale = fixed.unwrap_or(self.scale).clamp(MINIMUM, 1.0);
        self.cooldown = SETTLE_FRAMES;
    }

    pub fn set_target(&mut self, milliseconds: f32) {
        self.target = milliseconds.max(0.5);
    }

    pub fn update(&mut self, milliseconds: f32) {
        if self.fixed || milliseconds <= 0.0 {
            return;
        }
        let blend = if milliseconds > self.smoothed { 0.4 } else { 0.1 };
        self.smoothed += (milliseconds - self.smoothed) * blend;
        if self.cooldown > 0 {
            self.cooldown -= 1;
            return;
        }
        let load = self.smoothed / self.target;
        if (0.86..=1.0).contains(&load) {
            return;
        }
        let limit = if load > 1.0 { 0.8 } else { 1.04 };
        let factor = (0.95 / load).sqrt();
        let factor = if load > 1.0 {
            factor.max(limit)
        } else {
            factor.min(limit)
        };
        let next = (self.scale * factor).clamp(MINIMUM, 1.0);
        if next != self.scale {
            self.smoothed *= (next / self.scale).powi(2);
            self.scale = next;
            self.cooldown = SETTLE_FRAMES;
        }
    }

    pub fn size(&self, output: [u32; 2]) -> [u32; 2] {
        output.map(|side| (((side as f32 * self.scale / 8.0).round() as u32) * 8).clamp(8, side))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settle(cost_at_full: f32) -> ResolutionScaler {
        let mut scaler = ResolutionScaler::new(13.0, None);
        for _ in 0..3000 {
            scaler.update(2.0 + cost_at_full * scaler.scale.powi(2));
        }
        scaler
    }

    #[test]
    fn heavy_scene_settles_under_target_and_light_scene_reaches_full_size() {
        let heavy = settle(25.0);
        assert!(2.0 + 25.0 * heavy.scale.powi(2) <= 13.1);
        assert!(heavy.scale > 0.55);
        assert_eq!(settle(5.0).size([1920, 1080]), [1920, 1080]);
    }
}
