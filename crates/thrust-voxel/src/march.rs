use crate::chunk::between;
use crate::soil::Soil;
use thrust_core::math::{DVec3, IVec3, Vec3, vec3};

const CLOSEST: f32 = 0.2;
const HALVINGS: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Struck {
    pub place: DVec3,
    pub normal: Vec3,
    pub distance: f32,
    pub kind: u8,
}

impl Soil {
    pub(crate) fn depth(&self, place: DVec3) -> f32 {
        let at = place / f64::from(self.desc.size);
        let low = at.floor();
        let part = (at - low).as_vec3();
        between(IVec3::ZERO, IVec3::ONE)
            .map(|corner| {
                let weight = Vec3::ONE - (corner.as_vec3() - part).abs();
                self.grain(low.as_ivec3() + corner).voxels() * weight.element_product()
            })
            .sum()
    }

    pub fn strike(&self, from: DVec3, way: Vec3, reach: f32) -> Option<Struck> {
        let way = way.try_normalize()?;
        let size = self.desc.size;
        let at = |along: f32| from + (way * along).as_dvec3();
        let (mut free, mut along) = (0.0, 0.0);
        loop {
            let depth = self.depth(at(along));
            if depth < 0.0 {
                break;
            }
            if along >= reach {
                return None;
            }
            free = along;
            along = (along + (depth / self.ground.steepness().max(1.0)).max(CLOSEST) * size).min(reach);
        }
        for _ in 0..HALVINGS {
            let middle = (free + along) * 0.5;
            if self.depth(at(middle)) < 0.0 {
                along = middle;
            } else {
                free = middle;
            }
        }
        let place = at(along);
        let slope = |axis: Vec3| {
            let step = (axis * size * 0.5).as_dvec3();
            self.depth(place + step) - self.depth(place - step)
        };
        let normal = vec3(slope(Vec3::X), slope(Vec3::Y), slope(Vec3::Z)).normalize_or(-way);
        let inside = (place - (normal * size * 0.5).as_dvec3()) / f64::from(size);
        Some(Struck {
            place,
            normal,
            distance: along,
            kind: self.grain(inside.round().as_ivec3()).kind,
        })
    }
}
