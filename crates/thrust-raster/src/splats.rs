mod order;

use crate::backend::{Backend, BufferKind, BufferUse, Filter, Pixels, TextureLayout};
use crate::cascades::Eye;
use crate::scene::COPIES;
use order::Sorter;
use thrust_asset::Splats;
use thrust_core::bytemuck::cast_slice;
use thrust_core::math::{Affine3A, Mat4, Vec3, Vec3A};
use thrust_core::{Error, Result};

const MOST_CLOUDS: usize = 16;
const MOST_SPLATS: usize = 1 << 22;
const TEXELS: usize = 2;
const LARGEST_WIDTH: u32 = 2048;
const SAME_WAY: f32 = 0.9998;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SplatPlace {
    pub transform: Affine3A,
    pub opacity: f32,
    pub brightness: f32,
}

struct Cloud<B: Backend> {
    texture: B::Texture,
    orders: Vec<B::Buffer>,
    copy: usize,
    count: u32,
    sorter: Sorter,
    asked: Option<Vec3>,
    place: Option<SplatPlace>,
}

pub struct ShownSplats<'a, B: Backend> {
    pub splats: &'a B::Texture,
    pub order: &'a B::Buffer,
    pub count: u32,
    pub place: Mat4,
    pub opacity: f32,
    pub brightness: f32,
}

pub(crate) struct Clouds<B: Backend> {
    slots: Vec<Option<Cloud<B>>>,
    order: Vec<(f32, usize)>,
}

fn unknown() -> Error {
    Error::new("render.unknown", "unknown splats")
}

impl<B: Backend> Cloud<B> {
    fn new(device: &B, splats: &Splats) -> Result<Self> {
        let width = LARGEST_WIDTH.min(device.limits().largest_texture);
        let rows = (splats.len() * TEXELS).div_ceil(width as usize) as u32;
        if rows > device.limits().largest_texture {
            return Err(Error::new(
                "raster.limit",
                "too many splats for this graphics card",
            ));
        }
        let layout = TextureLayout::plain(Pixels::Splats, [width, rows], Filter::Exact, None);
        let texture = device.texture(layout)?;
        let across = width as usize / TEXELS;
        for (row, records) in splats.records.chunks(across).enumerate() {
            let place = [0, row, records.len() * TEXELS, 1];
            device.write_texture(&texture, 0, place, cast_slice(records))?;
        }
        let bytes = splats.len() * size_of::<u32>();
        let order = |_| device.buffer(BufferKind::Vertices, bytes, BufferUse::PerFrame);
        Ok(Self {
            texture,
            orders: (0..COPIES).map(order).collect::<Result<_>>()?,
            copy: 0,
            count: splats.len() as u32,
            sorter: Sorter::new(splats.places()),
            asked: None,
            place: None,
        })
    }

    fn follow(&mut self, device: &B, forward: Vec3) -> Result<()> {
        let Some(place) = self.place else {
            return Ok(());
        };
        let way = Vec3::from(place.transform.matrix3.transpose() * Vec3A::from(forward));
        let way = way.normalize_or(Vec3::NEG_Z);
        let first = self.asked.is_none();
        if self.asked.is_none_or(|asked| asked.dot(way) < SAME_WAY) {
            self.sorter.ask(way);
            self.asked = Some(way);
        }
        let next = (self.copy + 1) % COPIES;
        let buffer = &self.orders[next];
        let sent = self
            .sorter
            .take(first, |order| device.write_buffer(buffer, 0, cast_slice(order)));
        if let Some(outcome) = sent {
            outcome?;
            self.copy = next;
        }
        Ok(())
    }

    fn delete(self, device: &B) {
        device.delete_texture(self.texture);
        for buffer in self.orders {
            device.delete_buffer(buffer);
        }
    }
}

impl<B: Backend> Clouds<B> {
    pub fn new() -> Self {
        Self {
            slots: Vec::new(),
            order: Vec::with_capacity(MOST_CLOUDS),
        }
    }

    pub fn add(&mut self, device: &B, splats: &Splats) -> Result<usize> {
        let used = self.slots.iter().flatten().map(|cloud| cloud.count as usize);
        if used.sum::<usize>() + splats.len() > MOST_SPLATS {
            let text = format!("more than {MOST_SPLATS} splats");
            return Err(Error::new("raster.limit", text));
        }
        let free = self.slots.iter().position(Option::is_none);
        let index = free.unwrap_or(self.slots.len());
        if index == MOST_CLOUDS {
            return Err(Error::new("render.room", "no room for more splats"));
        }
        let cloud = Cloud::new(device, splats)?;
        if index == self.slots.len() {
            self.slots.push(None);
        }
        self.slots[index] = Some(cloud);
        Ok(index)
    }

    pub fn place(&mut self, index: usize, place: Option<SplatPlace>) -> Result<()> {
        let cloud = self.slots.get_mut(index).and_then(Option::as_mut);
        cloud.ok_or_else(unknown)?.place = place;
        Ok(())
    }

    pub fn remove(&mut self, device: &B, index: usize) -> Result<()> {
        let cloud = self.slots.get_mut(index).and_then(Option::take);
        cloud.ok_or_else(unknown)?.delete(device);
        Ok(())
    }

    pub fn shift(&mut self, way: Vec3) {
        for place in self
            .slots
            .iter_mut()
            .flatten()
            .filter_map(|cloud| cloud.place.as_mut())
        {
            place.transform.translation -= Vec3A::from(way);
        }
    }

    pub fn follow(&mut self, device: &B, eye: &Eye) -> Result<()> {
        self.order.clear();
        for (index, cloud) in self.slots.iter_mut().enumerate() {
            let Some(cloud) = cloud else { continue };
            cloud.follow(device, eye.forward)?;
            if let Some(place) = cloud.place.filter(|place| place.opacity > 0.0) {
                let middle = place.transform.transform_point3(cloud.sorter.middle());
                self.order.push((middle.distance_squared(eye.place), index));
            }
        }
        self.order.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        Ok(())
    }

    pub fn shown(&self) -> impl Iterator<Item = ShownSplats<'_, B>> {
        self.order.iter().filter_map(|(_, index)| {
            let cloud = self.slots[*index].as_ref()?;
            let place = cloud.place?;
            Some(ShownSplats {
                splats: &cloud.texture,
                order: &cloud.orders[cloud.copy],
                count: cloud.count,
                place: Mat4::from(place.transform),
                opacity: place.opacity.min(1.0),
                brightness: place.brightness.max(0.0),
            })
        })
    }

    pub fn bytes(&self) -> usize {
        let clouds = self.slots.iter().flatten();
        clouds
            .map(|cloud| {
                let orders = cloud.orders.iter().map(B::buffer_bytes).sum::<usize>();
                B::texture_bytes(&cloud.texture) + orders
            })
            .sum()
    }
}
