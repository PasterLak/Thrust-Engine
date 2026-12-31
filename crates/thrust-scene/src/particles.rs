use crate::ids::MeshId;
use thrust_core::math::Vec3;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ParticleShape {
    #[default]
    Soft,
    Streak,
    Chip,
    Puff,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Impact {
    #[default]
    Pass,
    Vanish,
    Stick,
    Bounce(f32),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ParticleKind {
    pub shape: ParticleShape,
    pub color: [Vec3; 2],
    pub size: [f32; 2],
    pub glow: f32,
    pub opacity: f32,
    pub gravity: f32,
    pub drag: f32,
    pub wind: f32,
    pub impact: Impact,
    pub stretch: f32,
    pub spin: f32,
    pub fade: f32,
    pub trail: f32,
    pub model: Option<MeshId>,
}

impl Default for ParticleKind {
    fn default() -> Self {
        Self {
            shape: ParticleShape::Soft,
            color: [Vec3::ONE; 2],
            size: [0.05; 2],
            glow: 0.0,
            opacity: 1.0,
            gravity: 1.0,
            drag: 0.2,
            wind: 0.0,
            impact: Impact::Pass,
            stretch: 0.0,
            spin: 0.0,
            fade: 0.3,
            trail: 0.0,
            model: None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Burst {
    pub kind: usize,
    pub count: u32,
    pub position: Vec3,
    pub radius: f32,
    pub direction: Vec3,
    pub spread: f32,
    pub speed: [f32; 2],
    pub life: [f32; 2],
}

impl Default for Burst {
    fn default() -> Self {
        Self {
            kind: 0,
            count: 1,
            position: Vec3::ZERO,
            radius: 0.0,
            direction: Vec3::Y,
            spread: std::f32::consts::PI,
            speed: [1.0; 2],
            life: [1.0; 2],
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ParticleRoom {
    pub kinds: Vec<ParticleKind>,
    pub capacity: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ParticleExtras {
    pub traced: bool,
    pub lamps: usize,
    pub trails: usize,
    pub models: usize,
}
