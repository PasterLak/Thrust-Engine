use std::collections::HashMap;
use thrust_asset::{Mesh, Vertex, encode_normal};
use thrust_core::math::{DVec2, Vec3, vec3};
use thrust_core::{Error, Result};

const STEP: f64 = 4.0;
const CELL: f64 = 64.0;
const SUNK: f64 = 0.12;
const JOIN: f64 = 40.0;
const KNOWN: f64 = 32.0;
const CURB: f32 = 0.5;

#[derive(Clone, Debug)]
pub struct Road {
    pub points: Vec<DVec2>,
    pub width: f32,
    pub shoulder: f32,
    pub smooth: f32,
}

#[derive(Clone, Copy, Debug)]
struct Post {
    at: DVec2,
    side: DVec2,
    height: f64,
    along: f64,
}

struct Way {
    posts: Vec<Post>,
    half: f64,
    shoulder: f64,
}

#[derive(Clone, Copy, Debug)]
struct Near {
    way: usize,
    away: f64,
    height: f64,
}

#[derive(Default)]
pub struct Roads {
    ways: Vec<Way>,
    cells: HashMap<[i64; 2], Vec<[u32; 2]>>,
}

fn curve(points: &[DVec2], index: usize, share: f64) -> DVec2 {
    let point = |step: isize| {
        let at = index as isize + step;
        let last = points.len() as isize - 1;
        match at {
            at if at < 0 => points[0] * 2.0 - points[1],
            at if at > last => points[last as usize] * 2.0 - points[last as usize - 1],
            at => points[at as usize],
        }
    };
    let own = [-1, 0, 1, 2].map(point);
    let mut knots = [0.0; 4];
    for next in 1..4 {
        knots[next] = knots[next - 1] + own[next].distance(own[next - 1]).sqrt().max(1e-6);
    }
    let time = knots[1] + (knots[2] - knots[1]) * share;
    let blend = |[a, b]: [DVec2; 2], [from, until]: [f64; 2]| a + (b - a) * ((time - from) / (until - from));
    let first = [0, 1, 2].map(|at| blend([own[at], own[at + 1]], [knots[at], knots[at + 1]]));
    let second = [0, 1].map(|at| blend([first[at], first[at + 1]], [knots[at], knots[at + 2]]));
    blend(second, [knots[1], knots[2]])
}

fn even(points: &[DVec2]) -> Vec<DVec2> {
    let mut posts = vec![points[0]];
    let mut last = points[0];
    let mut left = STEP;
    for index in 0..points.len() - 1 {
        let parts = (points[index].distance(points[index + 1]) * 2.0).ceil().max(8.0) as usize;
        for part in 1..=parts {
            let next = curve(points, index, part as f64 / parts as f64);
            let mut rest = last.distance(next);
            while rest >= left && rest > 0.0 {
                last = last.lerp(next, left / rest);
                rest = last.distance(next);
                posts.push(last);
                left = STEP;
            }
            left -= rest;
            last = next;
        }
    }
    if posts.len() < 2 || left < STEP * 0.5 {
        posts.push(last);
    }
    posts
}

fn soft(share: f64) -> f64 {
    let share = share.clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

impl Roads {
    pub fn add(&mut self, road: &Road, ground: &impl Fn(DVec2) -> f64) -> Result<usize> {
        let apart = road
            .points
            .windows(2)
            .all(|pair| pair[0].distance(pair[1]) > 0.01);
        if road.points.len() < 2 || !apart || road.width <= 0.0 {
            return Err(Error::new(
                "scene.road",
                "a road needs two places apart and a width".to_owned(),
            ));
        }
        let places = even(&road.points);
        let raw: Vec<f64> = places
            .iter()
            .map(|at| self.press(*at, ground(*at), 0.0))
            .collect();
        let joins: Vec<usize> = (0..places.len())
            .filter(|index| self.away(places[*index]) <= 0.0)
            .collect();
        let reach = (f64::from(road.smooth) / STEP * 0.5) as usize;
        let mean = |index: usize| {
            let reach = reach.min(index).min(raw.len() - 1 - index);
            let near = &raw[index - reach..=index + reach];
            let weight = |at: usize| (reach + 1 - at.abs_diff(reach)) as f64;
            let sum: f64 = near
                .iter()
                .enumerate()
                .map(|(at, height)| height * weight(at))
                .sum();
            sum / (reach + 1).pow(2) as f64
        };
        let height = |index: usize| {
            let steps = joins.iter().map(|join| join.abs_diff(index)).min();
            let join = steps.map_or(0.0, |steps| 1.0 - soft(steps as f64 * STEP / JOIN));
            mean(index) + (raw[index] - mean(index)) * join
        };
        let mut along = 0.0;
        let mut posts = Vec::with_capacity(places.len());
        for (index, at) in places.iter().enumerate() {
            let before = places[index.saturating_sub(1)];
            let after = places[(index + 1).min(places.len() - 1)];
            along += before.distance(*at);
            posts.push(Post {
                at: *at,
                side: (after - before).normalize_or_zero().perp(),
                height: height(index),
                along,
            });
        }
        let id = self.ways.len();
        let way = Way {
            posts,
            half: f64::from(road.width) * 0.5,
            shoulder: f64::from(road.shoulder.max(0.1)),
        };
        let wide = way.half + way.shoulder.max(KNOWN);
        for (index, pair) in way.posts.windows(2).enumerate() {
            let low = ((pair[0].at.min(pair[1].at) - wide) / CELL).floor().as_i64vec2();
            let high = ((pair[0].at.max(pair[1].at) + wide) / CELL).floor().as_i64vec2();
            for z in low.y..=high.y {
                for x in low.x..=high.x {
                    self.cells
                        .entry([x, z])
                        .or_default()
                        .push([id as u32, index as u32]);
                }
            }
        }
        self.ways.push(way);
        Ok(id)
    }

    pub fn len(&self) -> usize {
        self.ways.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ways.is_empty()
    }

    pub fn length(&self, road: usize) -> f32 {
        let last = self.ways.get(road).and_then(|way| way.posts.last());
        last.map_or(0.0, |post| post.along as f32)
    }

    pub fn walk(&self, road: usize, along: f32) -> Option<(DVec2, f32)> {
        let posts = &self.ways.get(road)?.posts;
        let along = f64::from(along).clamp(0.0, posts.last()?.along);
        let next = posts
            .partition_point(|post| post.along <= along)
            .clamp(1, posts.len() - 1);
        let [from, until] = [posts[next - 1], posts[next]];
        let share = (along - from.along) / (until.along - from.along).max(1e-9);
        let height = from.height + (until.height - from.height) * share;
        Some((from.at.lerp(until.at, share), height as f32))
    }

    fn near(&self, at: DVec2) -> impl Iterator<Item = Near> {
        let cell = (at / CELL).floor().as_i64vec2();
        let segments = self.cells.get(&[cell.x, cell.y]).map_or(&[][..], Vec::as_slice);
        segments
            .chunk_by(|one, two| one[0] == two[0])
            .filter_map(move |own| {
                let way = own[0][0] as usize;
                let posts = &self.ways[way].posts;
                let near = own.iter().map(|[_, index]| {
                    let [from, until] = [posts[*index as usize], posts[*index as usize + 1]];
                    let line = until.at - from.at;
                    let share = ((at - from.at).dot(line) / line.length_squared().max(1e-9)).clamp(0.0, 1.0);
                    Near {
                        way,
                        away: at.distance(from.at + line * share),
                        height: from.height + (until.height - from.height) * share,
                    }
                });
                near.min_by(|one, two| one.away.total_cmp(&two.away))
            })
    }

    pub fn away(&self, at: DVec2) -> f32 {
        let own = self.near(at).map(|near| near.away - self.ways[near.way].half);
        own.fold(f64::from(f32::MAX), f64::min) as f32
    }

    pub fn press(&self, at: DVec2, ground: f64, margin: f64) -> f64 {
        let (mut sum, mut weights, mut most, mut sunk) = (0.0, 0.0, 0.0f64, 0.0f64);
        for near in self.near(at) {
            let way = &self.ways[near.way];
            let out = near.away - way.half - margin;
            let weight = 1.0 - soft(out / way.shoulder);
            sum += near.height * weight;
            weights += weight;
            most = most.max(weight);
            sunk = sunk.max(1.0 - soft(out / (way.shoulder * 0.3)));
        }
        if weights <= 0.0 {
            return ground;
        }
        let sunk = if margin > 0.0 { sunk * SUNK } else { 0.0 };
        ground + (sum / weights - ground) * most - sunk
    }

    pub fn strip(&self, [corner, sides]: [DVec2; 2], lift: f32) -> Mesh {
        let mut mesh = Mesh::default();
        for (index, way) in self.ways.iter().enumerate() {
            let lift = lift + index as f32 * 0.004;
            for pair in way.posts.windows(2) {
                let at = pair[0].at;
                if at.cmpge(corner).all() && at.cmplt(corner + sides).all() {
                    way.pave([pair[0], pair[1]], corner, lift, &mut mesh);
                }
            }
        }
        mesh
    }
}

impl Way {
    fn pave(&self, posts: [Post; 2], corner: DVec2, lift: f32, mesh: &mut Mesh) {
        let first = mesh.vertices.len() as u32;
        let half = self.half as f32;
        for post in posts {
            let ahead = (posts[1].at - posts[0].at).as_vec2();
            let rise = (posts[1].height - posts[0].height) as f32;
            let up = vec3(ahead.x, rise, ahead.y).cross(Vec3::Y);
            let up = up.cross(vec3(ahead.x, rise, ahead.y)).normalize_or(Vec3::Y);
            let base = (post.at - corner).as_vec2();
            let side = post.side.as_vec2();
            for (across, drop) in [(-1.0, CURB), (-1.0, 0.0), (0.0, 0.0), (1.0, 0.0), (1.0, CURB)] {
                let place = base + side * (across * half);
                mesh.vertices.push(Vertex {
                    position: [place.x, post.height as f32 + lift - drop, place.y],
                    normal: encode_normal(up.to_array()),
                    uv: [across * half, (post.along % 1024.0) as f32],
                });
            }
        }
        for column in 0..4 {
            let near = first + column;
            let far = near + 5;
            mesh.indices.extend([near, near + 1, far, near + 1, far + 1, far]);
        }
    }
}
