use super::{Water, WaterDesc};
use thrust_core::Error;
use thrust_core::math::Vec3;

const MOST: usize = 1 << 22;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Kept {
    desc: WaterDesc,
    places: Vec<Vec3>,
    before: Vec<Vec3>,
    speeds: Vec<Vec3>,
    owed: f32,
    layer: u32,
    still: f32,
}

impl From<Water> for Kept {
    fn from(water: Water) -> Self {
        Self {
            desc: water.desc,
            places: water.drops.places,
            before: water.drops.before,
            speeds: water.drops.speeds,
            owed: water.owed,
            layer: water.layer,
            still: water.still,
        }
    }
}

impl TryFrom<Kept> for Water {
    type Error = Error;

    fn try_from(kept: Kept) -> Result<Self, Error> {
        let count = kept.places.len();
        let whole = count <= kept.desc.most
            && kept.desc.most <= MOST
            && [kept.before.len(), kept.speeds.len()] == [count; 2];
        if !whole {
            return Err(Error::new(
                "physics.bytes",
                "the drops of water do not fit together",
            ));
        }
        let mut water = Self::new(&kept.desc);
        water.drops.places.extend(kept.places);
        water.drops.before.extend(kept.before);
        water.drops.speeds.extend(kept.speeds);
        (water.owed, water.layer, water.still) = (kept.owed, kept.layer, kept.still);
        Ok(water)
    }
}
