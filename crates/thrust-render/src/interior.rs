use crate::frame::FrameData;
use crate::room_shadows::RoomShadows;
use crate::scene::SceneDesc;
use crate::{Interior, Lamp};
use thrust_core::bytemuck::{Pod, Zeroable};
use thrust_core::math::Vec3;

const LONG_MEMORY: f32 = 32.0;
const SHORT_MEMORY: f32 = 5.0;
const JUMP: f32 = 0.2;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct InteriorData {
    haze: f32,
    beam: u32,
    memory: f32,
    vignette: f32,
    grain: f32,
    bloom_floor: f32,
    bloom_strength: f32,
    saturation: f32,
    dust: Vec3,
    heat_size: f32,
    dust_center: [f32; 2],
    ground_fog: [f32; 2],
    heat: Vec3,
    chroma: f32,
    specks: f32,
    first_lamp: u32,
    pub lamp_atlas: u32,
    relief: f32,
    pub shadows: u64,
    adaptation: [f32; 2],
}

pub(crate) struct Rooms {
    pub interior: Interior,
    pub shadows: RoomShadows,
    colors: Vec<Vec3>,
    memory: f32,
}

impl Rooms {
    pub fn new(interior: Interior) -> Self {
        Self {
            interior,
            shadows: RoomShadows::new(),
            colors: Vec::new(),
            memory: LONG_MEMORY,
        }
    }

    pub fn enter(&mut self, desc: &SceneDesc) {
        self.colors = desc.lamps.iter().map(|lamp| lamp.color).collect();
        self.shadows.enter(desc);
    }

    pub fn set_lamp(&mut self, index: usize, lamp: &Lamp) {
        if let Some(color) = self.colors.get_mut(index) {
            let before = std::mem::replace(color, lamp.color);
            let jump = (before - lamp.color).abs().max_element();
            if self.interior.beam != Some(index) && jump > JUMP * before.max(lamp.color).max_element() {
                self.memory = SHORT_MEMORY;
            }
        }
        self.shadows.set_lamp(index, lamp);
    }

    pub fn remember(&mut self) {
        self.memory = (self.memory + 1.0).min(LONG_MEMORY);
    }

    pub fn apply(&self, first_lamp: usize, data: &mut FrameData) {
        let interior = &self.interior;
        data.studio = crate::studio::plain(interior.sky, interior.ambient, interior.exposure);
        data.interior = InteriorData {
            haze: interior.haze,
            beam: interior.beam.map_or(0, |lamp| (first_lamp + lamp) as u32 + 1),
            memory: self.memory,
            vignette: interior.vignette,
            grain: interior.grain,
            bloom_floor: interior.bloom_floor,
            bloom_strength: interior.bloom_strength,
            saturation: interior.saturation,
            dust: interior.dust,
            heat_size: interior.heat_size,
            dust_center: interior.dust_center,
            ground_fog: interior.ground_fog,
            heat: interior.heat,
            chroma: interior.chroma,
            specks: interior.specks,
            relief: interior.relief,
            adaptation: interior.adaptation,
            first_lamp: first_lamp as u32,
            ..data.interior
        };
        data.light_color = Vec3::ZERO;
        data.light_direction = Vec3::Y;
        data.moon_direction = interior.moon;
        data.night = 1.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lamp_that_jumps_shortens_the_memory_but_the_torch_does_not() {
        let mut rooms = Rooms::new(Interior {
            beam: Some(1),
            ..Interior::default()
        });
        rooms.colors = vec![Vec3::ONE, Vec3::ZERO];
        let gray = |level: f32| Lamp {
            color: Vec3::splat(level),
            ..Lamp::default()
        };
        rooms.set_lamp(1, &gray(1.0));
        rooms.set_lamp(0, &gray(0.9));
        assert_eq!(rooms.memory, LONG_MEMORY);
        rooms.set_lamp(0, &gray(0.0));
        assert_eq!(rooms.memory, SHORT_MEMORY);
        rooms.remember();
        assert_eq!(rooms.memory, SHORT_MEMORY + 1.0);
    }

    #[test]
    fn the_torch_is_counted_after_the_plain_lights() {
        let rooms = Rooms::new(Interior {
            beam: Some(2),
            ..Interior::default()
        });
        let mut data = FrameData::zeroed();
        rooms.apply(3, &mut data);
        assert_eq!((data.interior.beam, data.night), (6, 1.0));
    }
}
