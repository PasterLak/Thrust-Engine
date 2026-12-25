use crate::{Globe, MOST_GLOBES, Space};
use thrust_core::bytemuck::{Pod, Zeroable, bytes_of};
use thrust_core::world::Place;
use thrust_core::{Error, Result};

type Rows = [[f32; 4]; MOST_GLOBES];

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct GlobeData {
    ways: Rows,
    sizes: Rows,
    grounds: Rows,
    seconds: Rows,
    glows: Rows,
    airs: Rows,
    turns: Rows,
    suns: Rows,
    rings: Rows,
}

pub struct GlobeTable {
    space: Option<Space>,
    data: Box<GlobeData>,
    slots: [usize; MOST_GLOBES],
}

impl Default for GlobeTable {
    fn default() -> Self {
        Self {
            space: None,
            data: Box::new(GlobeData::zeroed()),
            slots: [0; MOST_GLOBES],
        }
    }
}

impl GlobeData {
    fn put(&mut self, index: usize, globe: &Globe, space: &Space, eye: Place) {
        let (seen, radius) = (globe.seen(eye), globe.radius);
        let share = |length: f64| (length / radius) as f32;
        let ring = globe.ring;
        let star = space.globes.get(space.star);
        let wide = star.map_or(0.0, |star| star.angle(globe.place));
        let sun = space.toward_star(globe.place).as_vec3();
        self.ways[index] = seen
            .toward
            .as_vec3()
            .extend(share(radius + seen.height))
            .to_array();
        self.sizes[index] = [share(seen.height), radius as f32, globe.bands, globe.clouds];
        self.grounds[index] = globe.colors[0].extend(share(globe.air_depth)).to_array();
        self.seconds[index] = globe.colors[1]
            .extend(ring.map_or(0.0, |ring| ring.cover))
            .to_array();
        self.glows[index] = globe
            .glow
            .extend(ring.map_or(0.0, |ring| share(ring.inner)))
            .to_array();
        self.airs[index] = globe
            .air
            .extend(ring.map_or(0.0, |ring| share(ring.outer)))
            .to_array();
        self.turns[index] = globe.turn.to_array();
        self.suns[index] = sun.extend(wide.min(1.0) as f32).to_array();
        self.rings[index] = ring.map_or([0.0; 4], |ring| ring.color.extend(0.0).to_array());
    }
}

impl GlobeTable {
    pub fn set(&mut self, space: Option<&Space>) -> Result<()> {
        let Some(space) = space else {
            self.space = None;
            return Ok(());
        };
        if space.globes.len() > MOST_GLOBES {
            let text = format!("more than {MOST_GLOBES} globes");
            return Err(Error::new("scene.limit", text));
        }
        match &mut self.space {
            Some(kept) => {
                kept.globes.clone_from(&space.globes);
                (kept.star, kept.air) = (space.star, space.air);
            }
            None => self.space = Some(space.clone()),
        }
        Ok(())
    }

    pub fn space(&self) -> Option<&Space> {
        self.space.as_ref()
    }

    pub fn slot(&self, globe: usize) -> usize {
        self.slots.get(globe).copied().unwrap_or(0)
    }

    pub fn count(&self) -> usize {
        self.space.as_ref().map_or(0, |space| space.globes.len())
    }

    pub fn air(&self) -> f32 {
        self.space.as_ref().map_or(1.0, |space| space.air.clamp(0.0, 1.0))
    }

    pub fn arrange(&mut self, eye: Place) -> Option<&[u8]> {
        let space = self.space.as_ref()?;
        let mut order: [(f64, usize); MOST_GLOBES] = [(f64::MAX, 0); MOST_GLOBES];
        for (index, globe) in space.globes.iter().enumerate() {
            order[index] = (globe.seen(eye).height, index);
        }
        let order = &mut order[..space.globes.len()];
        order.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        for (slot, (_, index)) in order.iter().enumerate() {
            self.slots[*index] = slot;
            self.data.put(slot, &space.globes[*index], space, eye);
        }
        Some(bytes_of(&*self.data))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use thrust_core::math::dvec3;

    #[test]
    fn the_nearest_globe_comes_first() {
        let globe = |x: f64| Globe {
            place: Place::meters(dvec3(x, 0.0, 0.0)),
            radius: 1.0e6,
            ..Globe::default()
        };
        let mut table = GlobeTable::default();
        assert!(table.arrange(Place::CENTER).is_none());
        assert_eq!((table.count(), table.air()), (0, 1.0));
        let space = Space {
            globes: vec![globe(5.0e9), globe(2.0e7), globe(-3.0e8)],
            star: 0,
            air: 0.25,
        };
        table.set(Some(&space)).unwrap();
        assert!(table.arrange(Place::CENTER).is_some());
        assert_eq!([0, 1, 2].map(|globe| table.slot(globe)), [2, 0, 1]);
        assert_eq!((table.count(), table.air()), (3, 0.25));
        let crowd = Space {
            globes: vec![globe(1.0e9); MOST_GLOBES + 1],
            ..space
        };
        assert!(table.set(Some(&crowd)).is_err());
    }
}
