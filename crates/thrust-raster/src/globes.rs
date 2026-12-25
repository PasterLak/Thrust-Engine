use crate::backend::{Backend, BufferKind, BufferUse};
use crate::scene::COPIES;
use thrust_core::bytemuck::{Pod, Zeroable, bytes_of};
use thrust_core::world::Place;
use thrust_core::{Error, Result};
use thrust_scene::{Globe, MOST_GLOBES, Space};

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

pub(crate) struct Globes<B: Backend> {
    space: Option<Space>,
    data: Box<GlobeData>,
    buffers: Vec<B::Buffer>,
    slots: [usize; MOST_GLOBES],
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

impl<B: Backend> Globes<B> {
    pub fn new(device: &B) -> Result<Self> {
        let size = size_of::<GlobeData>();
        let buffers = (0..COPIES).map(|_| device.buffer(BufferKind::Uniforms, size, BufferUse::PerFrame));
        Ok(Self {
            space: None,
            slots: [0; MOST_GLOBES],
            data: Box::new(GlobeData::zeroed()),
            buffers: buffers.collect::<Result<_>>()?,
        })
    }

    pub fn set(&mut self, space: Option<&Space>) -> Result<()> {
        let Some(space) = space else {
            self.space = None;
            return Ok(());
        };
        if space.globes.len() > MOST_GLOBES {
            let text = format!("more than {MOST_GLOBES} globes");
            return Err(Error::new("raster.limit", text));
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

    pub fn place(&self, ground: usize) -> [f32; 4] {
        let Some(space) = &self.space else {
            return [0.0, 1.0, 0.0, 0.0];
        };
        [
            space.globes.len() as f32,
            space.air.clamp(0.0, 1.0),
            1.0,
            self.slot(ground) as f32,
        ]
    }

    pub fn write(&mut self, device: &B, copy: usize, eye: Place) -> Result<()> {
        let Some(space) = &self.space else {
            return Ok(());
        };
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
        device.write_buffer(&self.buffers[copy], 0, bytes_of(&*self.data))
    }

    pub fn buffer(&self, copy: usize) -> &B::Buffer {
        &self.buffers[copy]
    }
}
