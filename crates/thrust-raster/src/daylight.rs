use crate::backend::Backend;
use crate::shelter::Shelter;
use crate::sky::Indoors;
use std::sync::Arc;
use thrust_core::Result;
use thrust_core::math::Vec3;
use thrust_scene::{BakedLight, BakedMood, PROBE_TEXELS, SceneDesc};

const PROBES_PER_FRAME: u32 = 2048;
const CHANGE: f32 = 0.01;
const JUMP: f32 = 0.25;
const SEEN: f32 = 0.8;
const TURN: f32 = 0.9999;

struct Baked {
    light: Arc<BakedLight>,
    moved: Vec3,
    texels: Vec<[u8; 4]>,
    wanted: Option<BakedMood>,
    row: u32,
}

#[derive(Default)]
pub(crate) struct Daylight {
    roofs: Shelter,
    baked: Option<Baked>,
}

fn away(from: &BakedMood, to: &BakedMood) -> f32 {
    let far = |from: Vec3, to: Vec3| (from - to).abs().max_element() / to.max_element().max(1e-6);
    let turn = if from.sun.dot(to.sun) < TURN {
        CHANGE * 1.5
    } else {
        0.0
    };
    let night = (from.night - to.night).abs();
    far(from.sky[0], to.sky[0])
        .max(far(from.sun_color, to.sun_color))
        .max(night)
        .max(turn)
}

impl Daylight {
    pub fn new(desc: &SceneDesc, roofs: bool, allowed: bool) -> Self {
        let baked = desc.baked.as_ref().filter(|_| allowed).map(|light| Baked {
            light: light.clone(),
            moved: Vec3::ZERO,
            texels: vec![[0; 4]; light.atlas().iter().product::<u32>() as usize],
            wanted: None,
            row: 0,
        });
        Self {
            roofs: if roofs && allowed && baked.is_none() {
                Shelter::new(desc)
            } else {
                Shelter::default()
            },
            baked,
        }
    }

    pub fn shift(&mut self, way: Vec3) {
        self.roofs.shift(way);
        if let Some(baked) = &mut self.baked {
            baked.moved += way;
        }
    }

    pub fn size(&self) -> [u32; 2] {
        self.baked
            .as_ref()
            .map_or_else(|| self.roofs.size(), |baked| baked.light.atlas())
    }

    pub fn pixels(&self) -> Vec<u8> {
        self.baked
            .as_ref()
            .map_or_else(|| self.roofs.pixels(), |baked| vec![0; baked.texels.len() * 4])
    }

    pub fn place(&self) -> [[f32; 4]; 2] {
        let Some(baked) = &self.baked else {
            return self.roofs.place();
        };
        let mut place = baked.light.place();
        for (side, moved) in place[0].iter_mut().zip(baked.moved.to_array()) {
            *side -= moved;
        }
        place
    }

    pub fn openness(&self, point: Vec3) -> f32 {
        let Some(baked) = &self.baked else {
            return self.roofs.openness(point);
        };
        let (open, inside) = baked.light.openness(point + baked.moved);
        1.0 + (open - 1.0) * inside
    }

    pub fn indoors(&self, point: Vec3, forward: Vec3, lamps: f32) -> Indoors {
        let open = self.openness(point);
        let seen = |baked: &Baked| {
            let place = point + baked.moved;
            let inside = baked.light.openness(place).1;
            let level = baked.light.meter(place, forward, baked.wanted.as_ref()?);
            Some(Indoors {
                open: (open * 2.0 - 1.0).max(0.0),
                level: lamps + (level * SEEN - lamps) * inside,
            })
        };
        let otherwise = Indoors { open, level: lamps };
        self.baked.as_ref().and_then(seen).unwrap_or(otherwise)
    }

    pub fn update<B: Backend>(&mut self, device: &B, map: &B::Texture, mood: BakedMood) -> Result<()> {
        let Some(baked) = &mut self.baked else {
            return Ok(());
        };
        let [width, height] = baked.light.atlas();
        let change = baked.wanted.map_or(f32::INFINITY, |wanted| away(&wanted, &mood));
        let finished = baked.row >= height;
        if change > JUMP || finished && change > CHANGE {
            baked.wanted = Some(mood);
            baked.row = 0;
        }
        let Some(wanted) = baked.wanted.filter(|_| baked.row < height) else {
            return Ok(());
        };
        let rows = (PROBES_PER_FRAME * PROBE_TEXELS / width).max(1);
        let count = if change > JUMP {
            height
        } else {
            rows.min(height - baked.row)
        };
        let texels = &mut baked.texels[..(count * width) as usize];
        baked.light.compose(&wanted, baked.row..baked.row + count, texels);
        let place = [0, baked.row, width, count].map(|side| side as usize);
        device.write_texture(map, 0, place, bytemuck::cast_slice(texels))?;
        baked.row += count;
        Ok(())
    }

    pub fn bytes(&self) -> usize {
        self.baked.as_ref().map_or(0, |baked| baked.texels.len() * 4)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_steps_of_the_day_wait_and_jumps_do_not() {
        let mood = |hour: f32, sky: f32| BakedMood {
            sky: [Vec3::splat(sky); 4],
            sun: Vec3::new(hour.cos(), hour.sin(), 0.0),
            sun_color: Vec3::ONE,
            night: 0.0,
        };
        let start = mood(1.0, 1.0);
        assert!(away(&start, &mood(1.0005, 1.001)) < CHANGE);
        let later = away(&start, &mood(1.05, 1.02));
        assert!(later > CHANGE && later < JUMP);
        assert!(away(&start, &mood(1.0, 2.0)) > JUMP);
    }
}
