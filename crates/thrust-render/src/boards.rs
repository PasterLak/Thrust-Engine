use crate::Canvas;
use crate::frame::{FrameData, PushData};
use crate::live::{limit, unknown};
use crate::renderer::{MAX_PANES, bent};
use crate::scene::Board;
use crate::turns::Turns;
use thrust_core::bytemuck::{Pod, Zeroable, cast_slice};
use thrust_core::math::{Affine3A, Vec2, Vec3, Vec4, vec2};
use thrust_core::{Error, Result};
use thrust_gpu::{BufferId, BufferKind, Commands, Gpu};

pub(crate) const MAX_BOARDS: usize = 32;
const MAX_PIXELS: usize = 8 << 20;
const GROUP: u32 = 8;
const NEAR: f32 = 0.02;
const BENT_PIECES: u32 = 8;
const BENT_SLACK: f32 = 4.0;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct BoardRecord {
    corner: Vec3,
    width: u32,
    right: Vec3,
    height: u32,
    down: Vec3,
    opacity: f32,
    pixels: u64,
    spare: [u32; 2],
}

struct Picture {
    size: [u32; 2],
    pixels: Vec<u32>,
    buffer: BufferId,
    dirty: Option<[usize; 2]>,
}

#[derive(Default)]
pub(crate) struct Slot {
    pub(crate) board: Option<Board>,
    picture: Option<Picture>,
}

#[derive(Clone, Copy)]
struct Job {
    record: u32,
    first: [u32; 2],
    groups: [u32; 2],
    distance: f32,
}

pub(crate) struct Boards {
    pub(crate) slots: Vec<Slot>,
    records: Turns,
    jobs: [Vec<Job>; MAX_PANES],
}

impl Boards {
    pub fn new(gpu: &mut Gpu) -> Result<Self> {
        let bytes = (MAX_BOARDS * size_of::<BoardRecord>()) as u64;
        Ok(Self {
            slots: (0..MAX_BOARDS).map(|_| Slot::default()).collect(),
            records: Turns::new(gpu, bytes, BufferKind::Upload)?,
            jobs: std::array::from_fn(|_| Vec::with_capacity(MAX_BOARDS)),
        })
    }

    pub fn place(&mut self, index: usize, board: Option<Board>) -> Result<()> {
        self.slots.get_mut(index).ok_or_else(|| unknown("board"))?.board = board;
        Ok(())
    }

    pub fn paint(&mut self, gpu: &mut Gpu, index: usize, canvas: &Canvas) -> Result<()> {
        let area = canvas.pixels().len();
        let others = self.slots.iter().enumerate().filter(|(other, _)| *other != index);
        let used: usize = others
            .filter_map(|(_, slot)| slot.picture.as_ref())
            .map(|picture| picture.pixels.len())
            .sum();
        if used + area > MAX_PIXELS {
            return Err(limit(&format!("more than {MAX_PIXELS} pixels on boards")));
        }
        if area == 0 {
            return Err(Error::new("render.board", "a board needs at least one pixel"));
        }
        let slot = self.slots.get_mut(index).ok_or_else(|| unknown("board"))?;
        if let Some(picture) = slot.picture.as_mut().filter(|old| old.size == canvas.size) {
            picture.change(canvas.pixels());
            return Ok(());
        }
        if let Some(old) = slot.picture.take() {
            gpu.release_buffer(old.buffer)?;
        }
        slot.picture = Some(Picture {
            size: canvas.size,
            pixels: canvas.pixels().to_vec(),
            buffer: gpu.create_buffer(area as u64 * 4, BufferKind::Device)?,
            dirty: Some([0, canvas.size[1] as usize]),
        });
        Ok(())
    }

    pub fn aim(&mut self, eye: usize, data: &FrameData) {
        let jobs = &mut self.jobs[eye];
        jobs.clear();
        for (index, slot) in self.slots.iter().enumerate() {
            let (Some(board), Some(_)) = (&slot.board, &slot.picture) else {
                continue;
            };
            if board.opacity <= 0.0 {
                continue;
            }
            if let Some((first, groups)) = area(board, data) {
                jobs.push(Job {
                    record: index as u32,
                    first,
                    groups,
                    distance: data.eye.distance(board.transform.translation.into()),
                });
            }
        }
        jobs.sort_unstable_by(|a, b| b.distance.total_cmp(&a.distance));
    }

    pub fn is_empty(&self, eye: usize) -> bool {
        self.jobs[eye].is_empty()
    }

    pub fn jobs(&self, eye: usize, push: PushData) -> impl Iterator<Item = (PushData, [u32; 2])> {
        self.jobs[eye].iter().map(move |job| {
            let push = PushData {
                source: job.record,
                target: job.first[0],
                step_size: job.first[1],
                ..push
            };
            (push, job.groups)
        })
    }

    pub fn write(&self, gpu: &mut Gpu) -> Result<u64> {
        let mut records = [BoardRecord::zeroed(); MAX_BOARDS];
        for (record, slot) in records.iter_mut().zip(&self.slots) {
            if let (Some(board), Some(picture)) = (&slot.board, &slot.picture) {
                *record = BoardRecord::new(board, picture, gpu.address(picture.buffer)?);
            }
        }
        let buffer = self.records.now(gpu);
        gpu.write(buffer, 0, cast_slice(&records))?;
        gpu.address(buffer)
    }

    pub fn upload(&mut self, commands: &mut Commands<'_>) -> Result<()> {
        let mut changed = false;
        for picture in self.slots.iter_mut().filter_map(|slot| slot.picture.as_mut()) {
            if let Some([first, last]) = picture.dirty.take() {
                let row = picture.size[0] as usize;
                let part = &picture.pixels[first * row..last * row];
                commands.write_buffer_at(picture.buffer, (first * row * 4) as u64, cast_slice(part))?;
                changed = true;
            }
        }
        if changed {
            commands.settle();
        }
        Ok(())
    }
}

impl Picture {
    fn change(&mut self, pixels: &[u32]) {
        let row = self.size[0] as usize;
        let differs = |(old, new): (&[u32], &[u32])| old != new;
        let mut pairs = self.pixels.chunks(row).zip(pixels.chunks(row));
        let Some(first) = pairs.position(differs) else {
            return;
        };
        let mut pairs = self.pixels.chunks(row).zip(pixels.chunks(row));
        let last = pairs.rposition(differs).unwrap_or(first) + 1;
        self.pixels[first * row..last * row].copy_from_slice(&pixels[first * row..last * row]);
        self.dirty = Some(match self.dirty {
            Some([low, high]) => [low.min(first), high.max(last)],
            None => [first, last],
        });
    }
}

impl BoardRecord {
    fn new(board: &Board, picture: &Picture, pixels: u64) -> Self {
        let [corner, right, down] = frame(board);
        Self {
            corner,
            right,
            down,
            width: picture.size[0],
            height: picture.size[1],
            opacity: board.opacity.min(1.0),
            pixels,
            spare: [0; 2],
        }
    }
}

fn frame(board: &Board) -> [Vec3; 3] {
    let Affine3A { matrix3, translation } = board.transform;
    let right = Vec3::from(matrix3.x_axis) * board.size[0];
    let down = Vec3::from(matrix3.y_axis) * -board.size[1];
    [Vec3::from(translation) - (right + down) * 0.5, right, down]
}

fn area(board: &Board, data: &FrameData) -> Option<([u32; 2], [u32; 2])> {
    let [corner, right, down] = frame(board);
    let toward = if data.parallel != 0 {
        -data.forward
    } else {
        data.eye - corner
    };
    if toward.dot(down.cross(right)) <= 0.0 {
        return None;
    }
    let output = Vec2::from_array(data.output_size.map(|side| side as f32));
    let clip = |u: f32, v: f32| -> Vec4 {
        let flat = data.view_projection * (corner + right * u + down * v).extend(1.0);
        bent(data.bend, flat)
    };
    let corners = [clip(0.0, 0.0), clip(1.0, 0.0), clip(1.0, 1.0), clip(0.0, 1.0)];
    let ahead = corners.iter().filter(|corner| corner.w > NEAR).count();
    if ahead == 0 {
        return None;
    }
    let (mut low, mut high) = (Vec2::ZERO, output);
    if ahead == corners.len() {
        let place = |corner: Vec4| (vec2(corner.x, -corner.y) / corner.w * 0.5 + 0.5) * output;
        (low, high) = (Vec2::INFINITY, Vec2::NEG_INFINITY);
        let (pieces, slack) = if data.bend.x > 0.0 {
            (BENT_PIECES, BENT_SLACK)
        } else {
            (1, 1.0)
        };
        for piece in 0..pieces {
            let part = piece as f32 / pieces as f32;
            let back = 1.0 - part;
            for (u, v) in [(part, 0.0), (1.0, part), (back, 1.0), (0.0, back)] {
                let spot = place(clip(u, v));
                (low, high) = (low.min(spot), high.max(spot));
            }
        }
        (low, high) = (low - slack, high + slack);
        low = low.max(Vec2::ZERO);
        high = high.min(output);
    }
    if low.cmpge(high).any() {
        return None;
    }
    let first = low.as_uvec2();
    let groups = (high.ceil().as_uvec2() - first).map(|side| side.div_ceil(GROUP));
    Some((first.to_array(), groups.to_array()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::renderer::projection;
    use thrust_core::math::vec3;

    fn seen(eye: Vec3) -> FrameData {
        let mut data = FrameData::zeroed();
        data.eye = eye;
        data.output_size = [800, 800];
        data.view_projection = projection(eye, Vec3::X, Vec3::Y, Vec3::NEG_Z);
        data
    }

    fn board() -> Board {
        Board {
            transform: Affine3A::from_translation(vec3(0.0, 0.0, -2.0)),
            size: [1.0, 0.5],
            opacity: 1.0,
        }
    }

    #[test]
    fn a_board_covers_only_its_own_rectangle_and_has_no_back() {
        let (first, groups) = area(&board(), &seen(Vec3::ZERO)).unwrap();
        assert_eq!(first, [299, 349]);
        assert_eq!(groups, [26, 13]);
        assert!(area(&board(), &seen(vec3(0.0, 0.0, -4.0))).is_none());
        assert!(area(&board(), &seen(vec3(9.0, 0.0, 0.0))).is_none());
    }

    #[test]
    fn the_bent_edges_of_a_wide_board_stay_inside_its_area() {
        let mut data = seen(Vec3::ZERO);
        data.bend = vec2(0.5, 1.0);
        let wide = Board {
            transform: Affine3A::from_translation(vec3(0.0, 0.8, -1.5)),
            size: [2.0, 0.4],
            opacity: 1.0,
        };
        let (first, groups) = area(&wide, &data).unwrap();
        let low = Vec2::from_array(first.map(|side| side as f32));
        let high = low + Vec2::from_array(groups.map(|side| (side * GROUP) as f32));
        for step in 0..=200 {
            let x = step as f32 * 0.01 - 1.0;
            for y in [0.6, 1.0] {
                let clip = bent(data.bend, data.view_projection * vec3(x, y, -1.5).extend(1.0));
                let spot = (vec2(clip.x, -clip.y) / clip.w * 0.5 + 0.5) * 800.0;
                assert!(spot.cmpge(low).all() && spot.cmple(high).all());
            }
        }
    }

    #[test]
    fn only_changed_rows_are_sent_again() {
        let mut picture = Picture {
            size: [4, 6],
            pixels: vec![0; 24],
            buffer: BufferId::default(),
            dirty: None,
        };
        picture.change(&[0; 24]);
        assert_eq!(picture.dirty, None);
        let mut pixels = vec![0; 24];
        pixels[9] = 1;
        picture.change(&pixels);
        pixels[17] = 1;
        picture.change(&pixels);
        assert_eq!(picture.dirty, Some([2, 5]));
        assert_eq!(picture.pixels, pixels);
    }
}
