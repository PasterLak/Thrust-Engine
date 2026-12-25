use super::{Bounce, Material, TAPS, Walls};
use std::f32::consts::PI;
use thrust_core::math::Vec3;

const WAYS: usize = 64;
const FARTHEST: f32 = 60.0;
const DECAY: [f32; 2] = [0.1, 12.0];
const LEVEL: f32 = 0.5;
const LOUDEST: f32 = 1.0;
const OPEN: [f32; 2] = [0.12, 0.42];
const TURN: f32 = 2.399_963_1;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    pub decay: [f32; 2],
    pub wet: f32,
    pub size: f32,
}

#[derive(Clone, Copy, Default)]
struct Look {
    distance: f32,
    absorb: [f32; 2],
    wall: bool,
}

pub(super) struct Survey {
    looks: [Look; WAYS],
    next: usize,
    seen: usize,
}

impl Default for Room {
    fn default() -> Self {
        Self::OUTSIDE
    }
}

impl Room {
    pub const OUTSIDE: Self = Self {
        decay: [0.2, 0.15],
        wet: 0.0,
        size: 1.0,
    };

    pub fn shoebox(size: Vec3, material: Material) -> Self {
        let area = 2.0 * (size.x * size.y + size.y * size.z + size.z * size.x);
        Self::sealed(size.element_product(), area, material.absorb)
    }

    fn sealed(volume: f32, area: f32, absorb: [f32; 2]) -> Self {
        let decay = [0, 1].map(|band| {
            let walls = -area * (1.0 - absorb[band].clamp(0.001, 0.99)).ln();
            let air = [0.0, 0.01][band] * volume;
            (0.161 * volume / (walls + air).max(1e-6)).clamp(DECAY[0], DECAY[1])
        });
        let reach = 0.057 * (volume / decay[0]).sqrt();
        Self {
            decay,
            wet: (LEVEL / reach.max(1e-3)).min(LOUDEST),
            size: (volume * 0.75 / PI).cbrt(),
        }
    }
}

fn way(index: usize) -> Vec3 {
    let y = 1.0 - (2 * index + 1) as f32 / WAYS as f32;
    let (sin, cos) = (index as f32 * TURN).sin_cos();
    let flat = (1.0 - y * y).sqrt();
    Vec3::new(flat * cos, y, flat * sin)
}

impl Survey {
    pub fn new() -> Self {
        Self {
            looks: [Look::default(); WAYS],
            next: 0,
            seen: 0,
        }
    }

    pub fn restart(&mut self) {
        self.seen = 0;
    }

    pub fn unknown(&self) -> bool {
        self.seen < WAYS
    }

    pub fn look(&mut self, walls: &impl Walls, from: Vec3, rays: usize) -> usize {
        let rays = if self.unknown() { WAYS } else { rays.min(WAYS) };
        for _ in 0..rays {
            let hit = walls.ray(from, way(self.next), FARTHEST);
            self.looks[self.next] = hit.map_or(Look::default(), |hit| Look {
                distance: hit.distance,
                absorb: hit.material.absorb,
                wall: true,
            });
            self.next = (self.next + 7) % WAYS;
            self.seen += 1;
        }
        rays
    }

    pub fn result(&self) -> (Room, [Bounce; TAPS]) {
        let (mut volume, mut absorb, mut hits) = (0.0, [0.0; 2], 0.0);
        let mut bounces = [Bounce::default(); TAPS];
        for (index, look) in self.looks.iter().enumerate().filter(|(_, look)| look.wall) {
            hits += 1.0;
            volume += look.distance.powi(3);
            absorb[0] += look.absorb[0];
            absorb[1] += look.absorb[1];
            let way = way(index);
            let axis = way.abs().max_position();
            let slot = axis * 2 + usize::from(way[axis] < 0.0);
            if bounces[slot].level == 0.0 || look.distance < bounces[slot].distance {
                bounces[slot] = Bounce {
                    way,
                    distance: look.distance,
                    level: (1.0 - look.absorb[0]).sqrt(),
                };
            }
        }
        if hits == 0.0 {
            return (Room::OUTSIDE, bounces);
        }
        let open = 1.0 - hits / WAYS as f32;
        let volume = (4.0 / 3.0 * PI * volume / hits).max(1.0);
        let area = 6.6 * volume.powf(2.0 / 3.0);
        let absorb = absorb.map(|sum| sum / hits * (1.0 - open) + open);
        let mut room = Room::sealed(volume, area, absorb);
        let inside = 1.0 - ((open - OPEN[0]) / (OPEN[1] - OPEN[0])).clamp(0.0, 1.0);
        let inside = inside * inside * (3.0 - 2.0 * inside);
        room.wet *= inside;
        for bounce in &mut bounces {
            bounce.level *= inside;
        }
        (room, bounces)
    }
}
