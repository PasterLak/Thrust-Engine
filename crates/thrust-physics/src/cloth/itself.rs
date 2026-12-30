use super::Cloth;
use thrust_core::math::Vec3;

const APART: f32 = 0.008;
const NEAR: f32 = 0.03;
const MOST: usize = 4;
const MARGIN: f32 = 0.1;
const EASE: f32 = 0.5;
const SOFT: f32 = 0.1;
const PATIENCE: f32 = 0.5;
const RUBS: f32 = 0.25;
const HASTE: f32 = 2.0;
const SHOVE: f32 = 0.002;
const EMPTY: u32 = u32::MAX;

#[derive(Clone, Copy)]
struct Meeting {
    particle: u32,
    corners: [u32; 3],
    side: f32,
    ease: f32,
}

#[derive(Default)]
pub(super) struct Itself {
    on: bool,
    heads: Vec<u32>,
    next: Vec<u32>,
    meetings: Vec<Meeting>,
    crossed: Vec<bool>,
    tangled: Vec<f32>,
}

fn weights([a, b, c]: [Vec3; 3], point: Vec3) -> Option<([f32; 3], f32)> {
    let (ab, ac, ap) = (b - a, c - a, point - a);
    let normal = ab.cross(ac);
    let size = normal.length_squared();
    if size < 1e-12 {
        return None;
    }
    let second = ap.cross(ac).dot(normal) / size;
    let third = ab.cross(ap).dot(normal) / size;
    Some((
        [1.0 - second - third, second, third],
        ap.dot(normal) / size.sqrt(),
    ))
}

fn passes((shares, height): ([f32; 3], f32), (others, other): ([f32; 3], f32)) -> bool {
    if height * other >= 0.0 {
        return false;
    }
    let part = height / (height - other);
    let mut pairs = shares.iter().zip(others);
    pairs.all(|(share, other)| share + (other - share) * part >= 0.0)
}

impl Itself {
    pub fn turn_on(&mut self, particles: usize, cells: usize) {
        self.on = true;
        self.heads = vec![EMPTY; (cells * 2).next_power_of_two()];
        self.next = vec![EMPTY; cells];
        self.meetings = Vec::with_capacity(particles * MOST);
        self.crossed = vec![false; particles];
        self.tangled = vec![0.0; particles];
    }

    fn slot(&self, cell: [i32; 3]) -> usize {
        let mixed = (cell[0].wrapping_mul(73_856_093))
            ^ (cell[1].wrapping_mul(19_349_663))
            ^ (cell[2].wrapping_mul(83_492_791));
        mixed as usize & (self.heads.len() - 1)
    }
}

impl Cloth {
    pub fn keep_off_itself(&mut self) {
        let [columns, rows] = self.desc.cells;
        self.itself.turn_on(self.positions.len(), columns * rows);
    }

    pub(super) fn find_meetings(&mut self, delta: f32) {
        if !self.itself.on {
            return;
        }
        let [columns, rows] = self.desc.cells;
        let stride = columns + 1;
        let width = (self.desc.size.x / columns as f32).max(self.desc.size.y / rows as f32) + NEAR;
        let cell_of = |place: Vec3| (place / width).floor().as_ivec3().to_array();
        let first = |quad: usize| quad / columns * stride + quad % columns;
        let itself = &mut self.itself;
        itself.heads.fill(EMPTY);
        itself.meetings.clear();
        itself.crossed.fill(false);
        for quad in 0..columns * rows {
            let corner = first(quad);
            let middle = (self.positions[corner] + self.positions[corner + stride + 1]) * 0.5;
            let slot = itself.slot(cell_of(middle));
            itself.next[quad] = itself.heads[slot];
            itself.heads[slot] = quad as u32;
        }
        for (particle, place) in self.positions.iter().enumerate() {
            let own = [(particle % stride) as i32, (particle / stride) as i32];
            let home = cell_of(*place);
            let start = itself.meetings.len();
            let nexts = [
                (own[0] < columns as i32).then_some(particle + 1),
                (own[1] < rows as i32).then_some(particle + stride),
            ];
            let mut seen = [usize::MAX; 27];
            for turn in 0..27 {
                let step = [turn % 3 - 1, turn / 3 % 3 - 1, turn / 9 - 1];
                let slot = itself.slot([home[0] + step[0], home[1] + step[1], home[2] + step[2]]);
                if seen.contains(&slot) {
                    continue;
                }
                seen[turn as usize] = slot;
                let mut quad = itself.heads[slot];
                while quad != EMPTY {
                    let corner = first(quad as usize);
                    let at = [quad as i32 % columns as i32, quad as i32 / columns as i32];
                    quad = itself.next[quad as usize];
                    let beside = |axis: usize| (at[axis] - 1..=at[axis] + 2).contains(&own[axis]);
                    if beside(0) && beside(1) {
                        continue;
                    }
                    let middle = (self.positions[corner] + self.positions[corner + stride + 1]) * 0.5;
                    if middle.distance_squared(*place) > width * width {
                        continue;
                    }
                    let (a, b) = (corner, corner + 1);
                    let (c, d) = (corner + stride, corner + stride + 1);
                    for corners in [[a, b, d], [a, d, c]] {
                        let places = corners.map(|corner| self.positions[corner]);
                        let Some((shares, height)) = weights(places, *place) else {
                            continue;
                        };
                        for next in nexts.into_iter().flatten() {
                            let other = weights(places, self.positions[next]);
                            if other.is_some_and(|other| passes((shares, height), other)) {
                                let caught = [particle, next, corners[0], corners[1], corners[2]];
                                caught.into_iter().for_each(|index| itself.crossed[index] = true);
                            }
                        }
                        let over = shares.iter().all(|share| *share > -MARGIN * 3.0);
                        if over && height.abs() < NEAR && itself.meetings.len() < start + MOST {
                            itself.meetings.push(Meeting {
                                particle: particle as u32,
                                corners: corners.map(|corner| corner as u32),
                                side: height.signum(),
                                ease: EASE,
                            });
                        }
                    }
                }
            }
        }
        for (time, crossed) in itself.tangled.iter_mut().zip(&itself.crossed) {
            *time = if *crossed { *time + delta } else { 0.0 };
        }
        let tangled = &itself.tangled;
        for meeting in &mut itself.meetings {
            let mut corners = meeting.corners.iter().chain([&meeting.particle]);
            if corners.any(|index| tangled[*index as usize] > PATIENCE) {
                meeting.ease = SOFT;
            }
        }
    }

    pub(super) fn calm_tangles(&mut self) {
        if !self.itself.on {
            return;
        }
        let tangled = &self.itself.tangled;
        if tangled.iter().all(|time| *time <= PATIENCE) {
            return;
        }
        for link in &self.links[..self.threads] {
            let (a, b) = (link.a as usize, link.b as usize);
            if tangled[a].max(tangled[b]) > PATIENCE {
                let rubbed = (self.velocities[b] - self.velocities[a]) * RUBS;
                self.velocities[a] += rubbed * self.free[a];
                self.velocities[b] -= rubbed * self.free[b];
            }
        }
        for (velocity, time) in self.velocities.iter_mut().zip(tangled) {
            if *time > PATIENCE {
                *velocity = velocity.clamp_length_max(HASTE);
            }
        }
    }

    pub(super) fn leave_itself(&mut self) {
        for meeting in &self.itself.meetings {
            let particle = meeting.particle as usize;
            let corners = meeting.corners.map(|corner| corner as usize);
            let places = corners.map(|corner| self.positions[corner]);
            let Some((shares, height)) = weights(places, self.positions[particle]) else {
                continue;
            };
            let short = APART - height * meeting.side;
            if short <= 0.0 || short > NEAR || shares.iter().any(|share| *share < -MARGIN) {
                continue;
            }
            let normal = (places[1] - places[0])
                .cross(places[2] - places[0])
                .normalize_or_zero()
                * meeting.side;
            let mut whole = self.free[particle];
            for (corner, share) in corners.iter().zip(shares) {
                whole += share * share * self.free[*corner];
            }
            if whole < 1e-4 {
                continue;
            }
            let push = normal * ((short * meeting.ease).min(SHOVE) / whole);
            self.positions[particle] += push * self.free[particle];
            for (corner, share) in corners.iter().zip(shares) {
                self.positions[*corner] -= push * (share * self.free[*corner]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ClothDesc, Wind};
    use thrust_core::math::{vec2, vec3};

    const SIDE: usize = 20;

    fn dropped(itself: bool) -> f32 {
        let mut cloth = Cloth::new(ClothDesc {
            cells: [SIDE; 2],
            size: vec2(1.0, 1.0),
            mass_per_area: 0.2,
            bend_compliance: 0.4,
            hoist: vec3(-0.5, 1.0, -0.5),
            edge: Vec3::Z,
            fly: Vec3::X,
            pole_radius: 0.0,
        });
        cloth.loosen();
        if !itself {
            cloth.itself = Itself::default();
        }
        let calm = Wind {
            velocity: Vec3::ZERO,
            turbulence: 0.0,
        };
        for index in 0..cloth.positions.len() {
            let column = index % (SIDE + 1);
            if column > SIDE / 2 {
                let place = &mut cloth.positions[index];
                *place = vec3(-place.x + 0.02, 1.06, place.z);
            } else {
                let place = cloth.positions[index];
                cloth.pin(index, Some(place));
            }
        }
        for _ in 0..180 {
            cloth.advance(1.0 / 90.0, calm);
        }
        let upper = cloth.positions.iter().enumerate();
        let upper = upper.filter(|(index, _)| (SIDE / 2 + 2..SIDE).contains(&(index % (SIDE + 1))));
        upper.map(|(_, place)| 1.0 - place.y).fold(f32::MIN, f32::max)
    }

    #[test]
    fn a_folded_sheet_does_not_pass_through_itself() {
        let (kept, free) = (dropped(true), dropped(false));
        assert!(kept < 0.02, "{kept}");
        assert!(free > 0.05, "{free}");
    }

    #[test]
    fn a_point_over_a_triangle_has_its_weights_and_height() {
        let corners = [Vec3::ZERO, Vec3::X, Vec3::Y];
        let (shares, height) = weights(corners, vec3(0.25, 0.5, 0.2)).unwrap();
        assert_eq!(shares, [0.25, 0.25, 0.5]);
        assert!((height - 0.2).abs() < 1e-6);
    }
}
