use super::{CASTS, CHOOSES, Moment, RAINY, Record, SEEN, SWAYS, chosen};
use crate::cascades::Volume;
use crate::motion::{hash, rooted};
use thrust_core::math::{Mat4, Vec4};

const LANES: usize = 4;
const LANE_BITS: usize = 16;
const BLOCK: usize = 32;
const EACH_STATE: u32 = 0x0101_0101;
const SPREAD: [u64; 1 << LANES] = spread();

pub(super) struct Instances<'a> {
    pub records: &'a [Record],
    pub spheres: &'a [[f32; 4]],
    pub meshes: &'a [u32],
    pub states: &'a [u8],
    pub floats: &'a [u32],
}

pub(super) struct Culling {
    masks: Vec<u64>,
    starts: Vec<u32>,
    counts: Vec<u32>,
    mesh_count: usize,
    pub visible: Vec<u32>,
}

const fn spread() -> [u64; 1 << LANES] {
    let mut table = [0; 1 << LANES];
    let mut bits = 0;
    while bits < table.len() {
        let mut lane = 0;
        while lane < LANES {
            table[bits] |= ((bits >> lane & 1) as u64) << (lane * LANE_BITS);
            lane += 1;
        }
        bits += 1;
    }
    table
}

fn lanes_with(states: u32, flag: u8) -> u32 {
    let set = states >> flag.trailing_zeros() & EACH_STATE;
    set.wrapping_mul(0x0102_0408) >> 24 & 0xF
}

fn hidden(record: &Record, state: u8, moment: &Moment) -> bool {
    if state & CHOOSES != 0 {
        return !chosen(record, moment.eye, moment.anchor);
    }
    if state & RAINY != 0 {
        return moment.environment.rain <= 0.05;
    }
    let snow = moment.environment.snow;
    if snow <= 0.0 {
        return false;
    }
    let root = rooted(record.rows[0][3], record.rows[2][3], moment.anchor);
    let bare = 0.2 + 0.5 * hash(root.x, root.y);
    snow * record.motion[2] > 0.9 || record.motion[1] < 0.0 && snow > bare
}

struct Balls {
    x: Vec4,
    y: Vec4,
    z: Vec4,
    radius: Vec4,
    near: u32,
    casts: u32,
}

impl Balls {
    fn new(spheres: &[[f32; 4]; LANES], states: u32, moment: &Moment) -> Self {
        let balls = Mat4::from_cols_array_2d(spheres).transpose();
        let [x, y, z, radius] = [balls.x_axis, balls.y_axis, balls.z_axis, balls.w_axis];
        let reach = radius * moment.pixels;
        let away = [x - moment.eye.x, y - moment.eye.y, z - moment.eye.z];
        let squared = away[0] * away[0] + away[1] * away[1] + away[2] * away[2];
        Self {
            x,
            y,
            z,
            radius,
            near: (reach * reach).cmpge(squared).bitmask(),
            casts: lanes_with(states, CASTS),
        }
    }
}

fn look(volume: &Volume, view: usize, balls: &[Balls], masks: &mut [u64]) {
    let wide = volume.wide();
    let smallest = Vec4::splat(volume.smallest);
    for (balls, mask) in balls.iter().zip(masks) {
        let large = if volume.shadow {
            balls.casts & balls.radius.cmpge(smallest).bitmask()
        } else {
            balls.near
        };
        if large != 0 {
            let shown = large & wide.touches([balls.x, balls.y, balls.z], balls.radius);
            *mask |= SPREAD[shown as usize] << view;
        }
    }
}

impl Culling {
    pub fn new(limit: usize, meshes: usize, views: usize) -> Self {
        Self {
            masks: vec![0; limit.div_ceil(LANES)],
            starts: vec![0; meshes * views + 1],
            counts: vec![0; meshes * views],
            mesh_count: meshes,
            visible: Vec::with_capacity(limit * views),
        }
    }

    pub fn run(&mut self, all: &Instances, views: &[Volume], moment: &Moment) {
        self.counts.fill(0);
        let groups = all.spheres.as_chunks::<LANES>().0;
        let states = all.states.as_chunks::<LANES>().0;
        for (block, spheres) in groups.chunks(BLOCK).enumerate() {
            let first = block * BLOCK;
            let states = &states[first..first + spheres.len()];
            let masks = &mut self.masks[first..first + spheres.len()];
            masks.fill(0);
            let seen =
                |states: &[u8; LANES]| u32::from_le_bytes(*states) & (EACH_STATE * u32::from(SEEN)) != 0;
            if !states.iter().any(seen) {
                continue;
            }
            let balls: [Balls; BLOCK] = std::array::from_fn(|place| {
                let place = place.min(spheres.len() - 1);
                Balls::new(&spheres[place], u32::from_le_bytes(states[place]), moment)
            });
            for (view, volume) in views.iter().enumerate() {
                look(volume, view, &balls, masks);
            }
        }
        for (group, states) in states.iter().enumerate() {
            let mut mask = self.masks[group];
            if mask == 0 {
                continue;
            }
            for (lane, state) in states.iter().enumerate() {
                let index = group * LANES + lane;
                let own = 0xFFFF << (lane * LANE_BITS);
                if mask & own == 0 {
                    continue;
                }
                let special = state & (CHOOSES | RAINY | SWAYS) != 0;
                if state & SEEN == 0 || special && hidden(&all.records[index], *state, moment) {
                    mask &= !own;
                }
            }
            self.masks[group] = mask;
            self.each(mask, group, all.meshes, |culling, slot, _| {
                culling.counts[slot] += 1
            });
        }
        for index in all.floats {
            self.counts[all.meshes[*index as usize] as usize] += 1;
        }
        let mut sum = 0;
        for (start, count) in self.starts.iter_mut().zip(&mut self.counts) {
            *start = sum;
            sum += *count;
            *count = 0;
        }
        self.starts[self.mesh_count * views.len()..].fill(sum);
        self.visible.resize(sum as usize, 0);
        for group in 0..groups.len() {
            self.each(self.masks[group], group, all.meshes, Self::list);
        }
        for index in all.floats {
            self.list(all.meshes[*index as usize] as usize, *index);
        }
    }

    fn each(&mut self, mut mask: u64, group: usize, meshes: &[u32], act: impl Fn(&mut Self, usize, u32)) {
        while mask != 0 {
            let bit = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            let index = group * LANES + bit / LANE_BITS;
            let slot = bit % LANE_BITS * self.mesh_count + meshes[index] as usize;
            act(self, slot, index as u32);
        }
    }

    fn list(&mut self, slot: usize, index: u32) {
        self.visible[(self.starts[slot] + self.counts[slot]) as usize] = index;
        self.counts[slot] += 1;
    }

    pub fn group(&self, view: usize, mesh: usize) -> [u32; 2] {
        let slot = view * self.mesh_count + mesh;
        [self.starts[slot], self.counts[slot]]
    }

    pub fn seen_by_eye(&mut self) -> &mut [u32] {
        let end = self.starts.get(self.mesh_count).map_or(0, |end| *end as usize);
        &mut self.visible[..end]
    }

    pub fn seen(&self, view: usize) -> u32 {
        let own = &self.counts[view * self.mesh_count..][..self.mesh_count];
        own.iter().sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cascades::Eye;
    use std::time::Instant;
    use thrust_core::Random;
    use thrust_core::math::{Vec2, Vec3};
    use thrust_scene::Environment;

    const MESHES: usize = 24;

    struct Crowd {
        records: Vec<Record>,
        spheres: Vec<[f32; 4]>,
        meshes: Vec<u32>,
        states: Vec<u8>,
    }

    fn crowd(count: usize) -> Crowd {
        let mut random = Random::new(7);
        let mut crowd = Crowd {
            records: vec![thrust_core::bytemuck::Zeroable::zeroed(); count],
            spheres: vec![[0.0; 4]; count],
            meshes: vec![0; count],
            states: vec![0; count],
        };
        for index in 0..count {
            let place = [random.unit() - 0.5, random.unit() * 0.02, random.unit() - 0.5].map(|x| x * 600.0);
            let record = &mut crowd.records[index];
            (record.rows[0][3], record.rows[2][3]) = (place[0], place[2]);
            record.motion = [0.2, random.unit() - 0.3, random.unit(), 1.0];
            crowd.spheres[index] = [place[0], place[1], place[2], 0.1 + random.unit() * 2.0];
            crowd.meshes[index] = (random.unit() * MESHES as f32) as u32 % MESHES as u32;
            crowd.states[index] = match index % 11 {
                0 => 0,
                1 | 2 => SEEN | SWAYS,
                3 => SEEN | RAINY,
                4 => SEEN | CASTS | SWAYS,
                5 => CASTS,
                6 => SEEN,
                _ => SEEN | CASTS,
            };
        }
        crowd
    }

    fn one_by_one(all: &Instances, views: &[Volume], moment: &Moment, lists: &mut [Vec<u32>]) {
        lists.iter_mut().for_each(Vec::clear);
        for index in 0..all.spheres.len() {
            let state = all.states[index];
            let special = state & (CHOOSES | RAINY | SWAYS) != 0;
            if state & SEEN == 0 || special && hidden(&all.records[index], state, moment) {
                continue;
            }
            let [x, y, z, radius] = all.spheres[index];
            let center = Vec3::new(x, y, z);
            let reach = radius * moment.pixels;
            let near = reach * reach >= center.distance_squared(moment.eye);
            for (view, volume) in views.iter().enumerate() {
                let large = if volume.shadow {
                    state & CASTS != 0 && radius >= volume.smallest
                } else {
                    near
                };
                if large && volume.touches(center, radius) {
                    lists[view * MESHES + all.meshes[index] as usize].push(index as u32);
                }
            }
        }
    }

    fn check(count: usize, rounds: usize, eye: Vec3) -> [f32; 2] {
        let crowd = crowd(count);
        let all = Instances {
            records: &crowd.records,
            spheres: &crowd.spheres,
            meshes: &crowd.meshes,
            states: &crowd.states,
            floats: &[],
        };
        let environment = Environment {
            snow: 0.4,
            ..Environment::default()
        };
        let moment = Moment {
            eye,
            time: 0.0,
            pixels: 300.0,
            environment: &environment,
            anchor: Vec2::ZERO,
        };
        let views: [Volume; 5] = std::array::from_fn(|index| {
            let volume = Eye::face(moment.eye, index, 0.8 + index as f32 * 0.1).volume();
            if index == 0 {
                volume
            } else {
                volume.casting(0.2 * index as f32, 40.0 * index as f32)
            }
        });
        let mut culling = Culling::new(count, MESHES, views.len());
        let mut lists = vec![Vec::new(); MESHES * views.len()];
        let mut times = [Vec::new(), Vec::new()];
        for _ in 0..rounds {
            let start = Instant::now();
            one_by_one(&all, &views, &moment, &mut lists);
            times[0].push(start.elapsed().as_secs_f32() * 1000.0);
            let start = Instant::now();
            culling.run(&all, &views, &moment);
            times[1].push(start.elapsed().as_secs_f32() * 1000.0);
        }
        for (slot, list) in lists.iter().enumerate() {
            let [start, count] = culling.group(slot / MESHES, slot % MESHES);
            assert_eq!(&culling.visible[start as usize..][..count as usize], list);
        }
        assert!(culling.visible.len() > 100);
        times.map(|mut times| {
            times.sort_unstable_by(f32::total_cmp);
            times[times.len() / 2]
        })
    }

    #[test]
    fn four_at_once_find_the_same_as_one_by_one() {
        check(4096, 1, Vec3::new(3.0, 1.7, 5.0));
    }

    #[test]
    #[ignore = "timing"]
    fn culling_time() {
        for (name, side) in [("many", 3.0), ("few", 290.0)] {
            let [single, wide] = check(100_000, 300, Vec3::new(side, 1.7, 5.0));
            println!(
                "{name} of 100000 seen by 5 views: one by one {single:.3} ms, four at once {wide:.3} ms"
            );
        }
    }
}
