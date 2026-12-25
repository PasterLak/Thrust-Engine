use crate::mesh::{Mesh, PolyId, Spot, flat};
use crate::shape::Costs;
use thrust_core::math::{Vec2, Vec3, vec3};

const NEAR: f32 = 2e-3;
const MOST_RECTS: usize = 512;
const TURNS: usize = 12;

#[derive(Clone, Copy, Debug)]
pub struct Trace {
    pub spot: Spot,
    pub free: bool,
    pub cost: f32,
    pub wall: Vec3,
}

const NORMALS: [Vec3; 4] = [Vec3::NEG_X, Vec3::NEG_Z, Vec3::X, Vec3::Z];

impl Mesh {
    fn next(&self, poly: PolyId, side: usize, along: f32) -> Option<PolyId> {
        let mut found = None;
        self.portals(poly, |portal| {
            if portal.side == side && along >= portal.low - NEAR && along <= portal.high + NEAR {
                found = Some(portal.to);
            }
            found.is_none()
        });
        found
    }

    pub fn trace(&self, from: &Spot, to: Vec3, costs: &Costs) -> Trace {
        let (start, end) = (flat(from.place), flat(to));
        let way = end - start;
        let length = way.length();
        let mut result = Trace {
            spot: *from,
            free: false,
            cost: 0.0,
            wall: Vec3::ZERO,
        };
        let mut passed = 0.0;
        for _ in 0..MOST_RECTS {
            let poly = result.spot.poly;
            let Some(rect) = self.rect(poly) else {
                return result;
            };
            let leave = |axis: usize| {
                let edge = if way[axis] > 0.0 {
                    rect.high[axis]
                } else if way[axis] < 0.0 {
                    rect.low[axis]
                } else {
                    return f32::INFINITY;
                };
                ((edge - start[axis]) / way[axis]).max(passed)
            };
            let times = [leave(0), leave(1)];
            let first = usize::from(times[1] < times[0]);
            let time = times[first].min(1.0);
            result.cost += (time - passed) * length * costs.of(rect.area);
            passed = time;
            let spot = if time < 1.0 { start + way * time } else { end };
            let held = spot.clamp(rect.low, rect.high);
            result.spot.place = vec3(held.x, rect.height(held), held.y);
            if times[first] >= 1.0 {
                result.free = true;
                return result;
            }
            let side = |axis: usize| if way[axis] > 0.0 { axis } else { axis + 2 };
            let open = |axis: usize| {
                let next = self.next(poly, side(axis), spot[1 - axis])?;
                costs.of(self.area(next)).is_finite().then_some(next)
            };
            let corner = (times[1 - first] - time) * length < NEAR;
            let next = open(first).or_else(|| if corner { open(1 - first) } else { None });
            let Some(next) = next else {
                result.wall = NORMALS[side(first)];
                return result;
            };
            result.spot.poly = next;
        }
        result
    }

    pub fn sees(&self, from: &Spot, to: &Spot, costs: &Costs) -> bool {
        let trace = self.trace(from, to.place, costs);
        trace.free
            && (trace.spot.poly == to.poly || (trace.spot.place.y - to.place.y).abs() < self.shape().step)
    }

    pub fn slide(&self, from: &Spot, to: Vec3, costs: &Costs) -> Spot {
        let mut spot = *from;
        for _ in 0..TURNS {
            let hit = self.trace(&spot, to, costs);
            let mut next = hit.spot;
            if hit.free {
                return next;
            }
            let along = if hit.wall.x == 0.0 {
                vec3(to.x, to.y, next.place.z)
            } else {
                vec3(next.place.x, to.y, to.z)
            };
            next = self.trace(&next, along, costs).spot;
            let way: Vec2 = flat(next.place) - flat(spot.place);
            spot = next;
            if way.length_squared() < NEAR * NEAR {
                break;
            }
        }
        spot
    }
}
