use crate::travel::{Root, Travel};
use crate::{Footage, Pose};
use thrust_asset::Skeleton;
use thrust_core::math::{Quat, Vec2, Vec3, vec2};
use thrust_core::{Error, Result};

pub(crate) const WIDTH: usize = 28;
pub(crate) const RATE: f32 = 30.0;
pub const GLANCES: [f32; 3] = [0.33, 0.67, 1.0];
const PATH: usize = 12;
const BLOCK: usize = 16;
const NUDGE: f32 = 1.0 / 60.0;
const LOW: f32 = 0.05;
const STILL: f32 = 0.45;
const TAIL: f32 = 0.2;

pub(crate) type Row = [f32; WIDTH];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Way {
    pub places: [Vec2; 3],
    pub facings: [Vec2; 3],
}

#[derive(Clone, Copy, Debug)]
pub struct Shot {
    pub clip: usize,
    pub looped: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Weights {
    pub places: f32,
    pub facings: f32,
    pub feet: f32,
    pub steps: f32,
    pub hips: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Rig {
    pub root: usize,
    pub hips: usize,
    pub feet: [usize; 2],
}

struct Take {
    shot: Shot,
    first: usize,
    count: usize,
    duration: f32,
}

pub struct Library {
    takes: Vec<Take>,
    rows: Vec<Row>,
    boxes: Vec<[Row; 2]>,
    planted: Vec<[bool; 2]>,
    scale: Row,
}

impl Default for Weights {
    fn default() -> Self {
        Self {
            places: 2.0,
            facings: 1.5,
            feet: 0.7,
            steps: 0.9,
            hips: 0.9,
        }
    }
}

impl Way {
    pub fn toward(velocity: Vec2, wish: Vec2, facing: Vec2, seconds: f32) -> Self {
        let rate = 1.0 / seconds.max(0.02);
        let place = |time: f32| wish * time + (velocity - wish) * ((1.0 - (-rate * time).exp()) / rate);
        let turn = |time: f32| {
            let share = 1.0 - (-rate * time).exp();
            let angle = facing.x.atan2(facing.y) * share;
            vec2(angle.sin(), angle.cos())
        };
        Self {
            places: GLANCES.map(place),
            facings: GLANCES.map(turn),
        }
    }

    pub(crate) fn write(&self, row: &mut Row) {
        for (index, (place, facing)) in self.places.iter().zip(self.facings).enumerate() {
            row[index * 2..index * 2 + 2].copy_from_slice(&place.to_array());
            row[6 + index * 2..8 + index * 2].copy_from_slice(&facing.to_array());
        }
    }
}

fn ahead(root: &Root, clip: &impl Footage, looped: bool, from: f32, seconds: f32) -> Travel {
    let duration = clip.duration();
    if !looped {
        return root.between(clip, from, (from + seconds).min(duration));
    }
    let (mut travel, mut time, mut left) = (Travel::default(), from, seconds);
    while time + left >= duration {
        travel = travel.then(root.between(clip, time, duration));
        left -= duration - time;
        time = 0.0;
    }
    travel.then(root.between(clip, time, time + left))
}

fn apart(row: &Row, other: &Row) -> f32 {
    let mut sum = 0.0;
    for (four, others) in row.as_chunks::<4>().0.iter().zip(other.as_chunks::<4>().0) {
        for lane in 0..4 {
            let gap = four[lane] - others[lane];
            sum += gap * gap;
        }
    }
    sum
}

fn outside(row: &Row, [low, high]: &[Row; 2]) -> f32 {
    let mut sum = 0.0;
    for index in 0..WIDTH {
        let gap = row[index] - row[index].clamp(low[index], high[index]);
        sum += gap * gap;
    }
    sum
}

struct Watcher<'a, F> {
    skeleton: &'a Skeleton,
    clip: &'a F,
    rig: Rig,
    root: Root,
    pose: Pose,
}

impl<F: Footage> Watcher<'_, F> {
    fn points(&mut self, time: f32) -> [Vec3; 3] {
        self.pose.reset(self.skeleton);
        self.pose.sample(self.clip, time);
        self.root.strip(&mut self.pose);
        self.pose.place(self.skeleton);
        [self.rig.feet[0], self.rig.feet[1], self.rig.hips].map(|joint| self.pose.at(joint))
    }

    fn row(&mut self, time: f32, looped: bool) -> (Row, [f32; 2]) {
        let duration = self.clip.duration();
        let here = self.points(time);
        let seconds = if looped {
            NUDGE
        } else {
            NUDGE.min(duration - time).max(1e-3)
        };
        let next = if looped {
            (time + seconds) % duration
        } else {
            time + seconds
        };
        let travel = ahead(&self.root, self.clip, looped, time, seconds);
        let soon = self.points(next);
        let turn = Quat::from_rotation_y(travel.yaw);
        let speeds: [Vec3; 3] =
            std::array::from_fn(|index| (travel.offset + turn * soon[index] - here[index]) / seconds);
        let glances = GLANCES.map(|glance| ahead(&self.root, self.clip, looped, time, glance));
        let way = Way {
            places: glances.map(|travel| vec2(travel.offset.x, travel.offset.z)),
            facings: glances.map(|travel| vec2(travel.yaw.sin(), travel.yaw.cos())),
        };
        let mut row = [0.0; WIDTH];
        way.write(&mut row);
        let parts = [here[0], here[1], speeds[0], speeds[1], speeds[2]];
        for (index, part) in parts.into_iter().enumerate() {
            row[PATH + index * 3..PATH + 3 + index * 3].copy_from_slice(&part.to_array());
        }
        (row, [speeds[0].length(), speeds[1].length()])
    }
}

impl Library {
    pub fn new(
        skeleton: &Skeleton,
        clips: &[impl Footage],
        shots: &[Shot],
        rig: Rig,
        weights: &Weights,
    ) -> Result<Self> {
        let (mut takes, mut rows, mut planted) = (Vec::new(), Vec::new(), Vec::new());
        for shot in shots {
            let clip = clips
                .get(shot.clip)
                .ok_or_else(|| Error::new("animation.library", "a shot names a clip that is not there"))?;
            let duration = clip.duration();
            let used = if shot.looped { duration } else { duration - TAIL };
            let count = (used * RATE).floor().max(1.0) as usize;
            let mut watcher = Watcher {
                skeleton,
                clip,
                rig,
                root: Root::new(skeleton, rig.root),
                pose: Pose::rest(skeleton),
            };
            let first = rows.len();
            let mut speeds = Vec::with_capacity(count);
            for index in 0..count {
                let (row, speed) = watcher.row(index as f32 / RATE, shot.looped);
                rows.push(row);
                speeds.push(speed);
            }
            let height = |foot: usize| PATH + foot * 3 + 1;
            let lowest = [0, 1].map(|foot| {
                rows[first..]
                    .iter()
                    .map(|row| row[height(foot)])
                    .fold(f32::MAX, f32::min)
            });
            planted.extend(rows[first..].iter().zip(speeds).map(|(row, speed)| {
                [0, 1].map(|foot| speed[foot] < STILL && row[height(foot)] < lowest[foot] + LOW)
            }));
            takes.push(Take {
                shot: *shot,
                first,
                count,
                duration,
            });
        }
        if rows.is_empty() {
            return Err(Error::new(
                "animation.library",
                "a library needs at least one shot",
            ));
        }
        let scale = scale_of(&rows, weights);
        for row in &mut rows {
            row.iter_mut()
                .zip(scale)
                .for_each(|(value, scale)| *value *= scale);
        }
        let boxes = rows.chunks(BLOCK).map(|rows| {
            let mut edges = [rows[0]; 2];
            for row in rows {
                for (index, value) in row.iter().enumerate() {
                    edges[0][index] = edges[0][index].min(*value);
                    edges[1][index] = edges[1][index].max(*value);
                }
            }
            edges
        });
        Ok(Self {
            takes,
            boxes: boxes.collect(),
            rows,
            planted,
            scale,
        })
    }

    pub fn frames(&self) -> usize {
        self.rows.len()
    }

    pub fn bytes(&self) -> usize {
        self.rows.len() * (size_of::<Row>() + 2) + self.boxes.len() * size_of::<[Row; 2]>()
    }

    pub(crate) fn shots(&self) -> impl Iterator<Item = Shot> + '_ {
        self.takes.iter().map(|take| take.shot)
    }

    pub(crate) fn frame(&self, take: usize, phase: f32) -> usize {
        let take = &self.takes[take];
        take.first + ((phase * take.duration * RATE) as usize).min(take.count - 1)
    }

    pub(crate) fn planted(&self, frame: usize) -> [bool; 2] {
        self.planted[frame]
    }

    pub(crate) fn place(&self, frame: usize) -> (usize, f32) {
        let take = self.takes.partition_point(|take| take.first <= frame) - 1;
        let shown = &self.takes[take];
        (take, (frame - shown.first) as f32 / RATE / shown.duration)
    }

    pub(crate) fn query(&self, frame: usize, way: &Way) -> Row {
        let mut path = [0.0; WIDTH];
        way.write(&mut path);
        let mut row = self.rows[frame];
        for index in 0..PATH {
            row[index] = path[index] * self.scale[index];
        }
        row
    }

    pub(crate) fn cost(&self, query: &Row, frame: usize) -> f32 {
        apart(query, &self.rows[frame])
    }

    pub(crate) fn nearest(&self, query: &Row, mut best: (f32, usize)) -> (f32, usize) {
        for (block, edges) in self.boxes.iter().enumerate() {
            if outside(query, edges) >= best.0 {
                continue;
            }
            let first = block * BLOCK;
            let last = (first + BLOCK).min(self.rows.len());
            for (index, row) in self.rows[first..last].iter().enumerate() {
                let cost = apart(query, row);
                if cost < best.0 {
                    best = (cost, first + index);
                }
            }
        }
        best
    }
}

fn scale_of(rows: &[Row], weights: &Weights) -> Row {
    let groups = [
        (0, 6, weights.places),
        (6, 12, weights.facings),
        (12, 18, weights.feet),
        (18, 24, weights.steps),
        (24, 27, weights.hips),
    ];
    let mut scale = [0.0; WIDTH];
    for (from, to, weight) in groups {
        let mut spread = 0.0;
        for index in from..to {
            let mean = rows.iter().map(|row| row[index]).sum::<f32>() / rows.len() as f32;
            let square = rows.iter().map(|row| (row[index] - mean).powi(2)).sum::<f32>();
            spread += (square / rows.len() as f32).sqrt();
        }
        let spread = (spread / (to - from) as f32).max(0.05);
        scale[from..to].fill(weight / spread);
    }
    scale
}
