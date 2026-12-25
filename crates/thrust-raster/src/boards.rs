use crate::backend::{Backend, Filter, Pixels, TextureLayout};
use crate::cascades::Eye;
use thrust_core::bytemuck::cast_slice;
use thrust_core::math::{Mat4, Vec3, Vec3A};
use thrust_core::{Error, Result};
use thrust_scene::{Board, Canvas};

const MOST_BOARDS: usize = 32;
const MOST_PIXELS: usize = 8 << 20;

struct Picture<B: Backend> {
    size: [u32; 2],
    pixels: Vec<u32>,
    texture: B::Texture,
}

struct Slot<B: Backend> {
    board: Option<Board>,
    picture: Option<Picture<B>>,
}

pub(crate) struct Boards<B: Backend> {
    slots: Vec<Slot<B>>,
    order: Vec<(f32, usize)>,
}

fn unknown() -> Error {
    Error::new("render.unknown", "unknown board")
}

fn changed(old: &[u32], new: &[u32], width: usize) -> Option<[usize; 2]> {
    let differs = |(old, new): (&[u32], &[u32])| old != new;
    let rows = || old.chunks(width).zip(new.chunks(width));
    let first = rows().position(differs)?;
    let last = rows().rposition(differs)?;
    Some([first, last + 1])
}

impl<B: Backend> Boards<B> {
    pub fn new() -> Self {
        let empty = || Slot {
            board: None,
            picture: None,
        };
        Self {
            slots: std::iter::repeat_with(empty).take(MOST_BOARDS).collect(),
            order: Vec::with_capacity(MOST_BOARDS),
        }
    }

    pub fn place(&mut self, index: usize, board: Option<Board>) -> Result<()> {
        self.slots.get_mut(index).ok_or_else(unknown)?.board = board;
        Ok(())
    }

    pub fn shift(&mut self, way: Vec3) {
        for board in self.slots.iter_mut().filter_map(|slot| slot.board.as_mut()) {
            board.transform.translation -= Vec3A::from(way);
        }
    }

    pub fn paint(&mut self, device: &B, index: usize, canvas: &Canvas) -> Result<()> {
        let (size, pixels) = (canvas.size, canvas.pixels());
        if pixels.is_empty() {
            return Err(Error::new("render.board", "a board needs at least one pixel"));
        }
        let others = self.slots.iter().enumerate().filter(|(other, _)| *other != index);
        let used = others.filter_map(|(_, slot)| slot.picture.as_ref());
        if used.map(|picture| picture.pixels.len()).sum::<usize>() + pixels.len() > MOST_PIXELS {
            let text = format!("more than {MOST_PIXELS} pixels on boards");
            return Err(Error::new("raster.limit", text));
        }
        let slot = self.slots.get_mut(index).ok_or_else(unknown)?;
        let width = size[0] as usize;
        if let Some(picture) = slot.picture.as_mut().filter(|old| old.size == size) {
            let Some([first, end]) = changed(&picture.pixels, pixels, width) else {
                return Ok(());
            };
            let rows = first * width..end * width;
            picture.pixels[rows.clone()].copy_from_slice(&pixels[rows.clone()]);
            let place = [0, first, width, end - first];
            return device.write_texture(&picture.texture, 0, place, cast_slice(&pixels[rows]));
        }
        let layout = TextureLayout::plain(Pixels::Rgba8, size, Filter::Smooth, Some(cast_slice(pixels)));
        let picture = Picture {
            size,
            pixels: pixels.to_vec(),
            texture: device.texture(layout)?,
        };
        if let Some(old) = slot.picture.replace(picture) {
            device.delete_texture(old.texture);
        }
        Ok(())
    }

    pub fn sort(&mut self, eye: Vec3) {
        self.order.clear();
        for (index, slot) in self.slots.iter().enumerate() {
            let Some(board) = slot.board.filter(|board| board.opacity > 0.0) else {
                continue;
            };
            if slot.picture.is_some() {
                let away = eye - Vec3::from(board.transform.translation);
                self.order.push((away.length_squared(), index));
            }
        }
        self.order.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
    }

    pub fn shown(&self, eye: &Eye, matrix: Mat4) -> impl Iterator<Item = (&B::Texture, Mat4, f32)> {
        let place = eye.place;
        self.order.iter().filter_map(move |(_, index)| {
            let slot = &self.slots[*index];
            let (board, picture) = (slot.board?, slot.picture.as_ref()?);
            let away = place - Vec3::from(board.transform.translation);
            if away.dot(board.transform.matrix3.z_axis.into()) <= 0.0 {
                return None;
            }
            let size = Vec3::new(board.size[0], board.size[1], 1.0);
            let quad = Mat4::from(board.transform) * Mat4::from_scale(size);
            Some((&picture.texture, matrix * quad, board.opacity.min(1.0)))
        })
    }

    pub fn bytes(&self) -> usize {
        let pictures = self.slots.iter().filter_map(|slot| slot.picture.as_ref());
        pictures.map(|picture| B::texture_bytes(&picture.texture)).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_changed_rows_are_sent() {
        let old = [0; 12];
        let mut new = old;
        assert_eq!(changed(&old, &new, 3), None);
        new[4] = 1;
        new[8] = 1;
        assert_eq!(changed(&old, &new, 3), Some([1, 3]));
    }
}
