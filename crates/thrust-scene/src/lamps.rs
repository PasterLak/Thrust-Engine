use thrust_core::math::Vec3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub direction: Vec3,
    pub up: Vec3,
    pub inner: f32,
    pub outer: f32,
    pub cookie: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Panel {
    pub direction: Vec3,
    pub up: Vec3,
    pub size: [f32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lamp {
    pub position: Vec3,
    pub radius: f32,
    pub color: Vec3,
    pub clearance: f32,
    pub bulb: f32,
    pub spot: Option<Spot>,
    pub panel: Option<Panel>,
    pub profile: Option<usize>,
    pub night_only: bool,
}

impl Default for Lamp {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            radius: 10.0,
            color: Vec3::ZERO,
            clearance: 0.05,
            bulb: 0.03,
            spot: None,
            panel: None,
            profile: None,
            night_only: false,
        }
    }
}

impl Lamp {
    pub fn toward(&self, way: Vec3) -> f32 {
        if let Some(panel) = self.panel {
            let area = panel.size[0] * panel.size[1];
            return area * panel.direction.normalize_or(Vec3::NEG_Y).dot(way).clamp(0.0, 1.0);
        }
        let Some(spot) = self.spot else {
            return 1.0;
        };
        let edge = spot.outer.clamp(0.01, 3.1).cos();
        let sharpness = 1.0 / (spot.inner.clamp(0.0, 3.0).cos() - edge).max(1e-3);
        let along = spot.direction.normalize_or(Vec3::NEG_Y).dot(way);
        ((along - edge) * sharpness).clamp(0.0, 1.0)
    }
}
