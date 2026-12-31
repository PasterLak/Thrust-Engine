use crate::baked::{BakedLight, Glow, LAMPS, NIGHT_LAMPS, SKY, SUNS, WALL_STEPS};
use crate::{Lamp, Material, MaterialFlags, Motion, SceneDesc, Visibility};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use thrust_asset::{AssetStore, TextureJob, TextureKind, decode_normal, mean_color};
use thrust_core::math::{UVec3, Vec3};
use thrust_core::{Error, Result};
use thrust_spatial::{Aabb, Bvh, Ray};

const FAR: f32 = 1.0e4;
const LIFT: f32 = 2.0e-3;
const GROUND: f32 = 0.28;
const MOST_TRIANGLES: usize = 1 << 23;
const BLIND: f32 = 0.25;
const SPREADS: usize = 4;
const BATCH: usize = 64;
const BRIGHTNESS: Vec3 = Vec3::new(0.2126, 0.7152, 0.0722);
const PLAIN: Vec3 = Vec3::splat(0.5);

#[derive(Clone, Debug)]
pub struct BakeDesc {
    pub low: Vec3,
    pub high: Vec3,
    pub cell: f32,
    pub rays: u32,
    pub bounces: u32,
    pub suns: Vec<Vec3>,
    pub threads: usize,
}

impl Default for BakeDesc {
    fn default() -> Self {
        Self {
            low: Vec3::ZERO,
            high: Vec3::ZERO,
            cell: 0.5,
            rays: 2048,
            bounces: 4,
            suns: Vec::new(),
            threads: 0,
        }
    }
}

struct Facet {
    corner: Vec3,
    sides: [Vec3; 2],
    normal: Vec3,
    color: Vec3,
}

struct Shine {
    lamp: Lamp,
    layer: usize,
}

struct Solid {
    facets: Vec<Facet>,
    tree: Bvh,
    shines: Vec<Shine>,
    suns: Vec<Vec3>,
}

#[derive(Clone, Copy, Default)]
struct Sum {
    color: Vec3,
    toward: Vec3,
}

struct Found {
    open: f32,
    walls: u32,
    sums: Vec<Sum>,
}

fn walls_of(shares: [f32; 6]) -> u32 {
    let code = |share: f32| (share.clamp(0.0, 1.0) * WALL_STEPS as f32) as u32;
    let codes = shares
        .iter()
        .zip(0..)
        .map(|(share, slot)| code(*share) << (slot * 5));
    codes.sum::<u32>() | 1 << 30
}

impl BakedLight {
    fn probe(&self, index: usize) -> UVec3 {
        let index = index as u32;
        let row = index / self.size.x;
        UVec3::new(index % self.size.x, row / self.size.z, row % self.size.z)
    }

    fn position(&self, index: usize) -> Vec3 {
        self.origin + self.probe(index).as_vec3() * self.cell
    }
}

impl Sum {
    fn add(&mut self, light: Vec3, way: Vec3) {
        self.color += light;
        self.toward += way * light.dot(BRIGHTNESS);
    }

    fn glow(&self) -> Glow {
        Glow {
            color: self.color,
            toward: self.toward / self.color.dot(BRIGHTNESS).max(1e-9),
        }
    }
}

fn stops(material: &Material) -> bool {
    let airy = [
        MaterialFlags::FOLIAGE,
        MaterialFlags::GRASS,
        MaterialFlags::NEEDLES,
        MaterialFlags::SEA,
        MaterialFlags::GLASS,
    ];
    !material.cutout && !airy.into_iter().any(|flag| material.flags.contains(flag))
}

fn color(material: &Material, store: &AssetStore) -> Result<Vec3> {
    let tint = Vec3::from(material.color);
    let Some(path) = material.albedo.clone() else {
        return Ok(tint);
    };
    let kind = TextureKind::Color;
    Ok(tint * Vec3::from(mean_color(&TextureJob { path, kind }, store)?))
}

impl Facet {
    fn cross(&self, ray: &Ray, most: f32) -> Option<f32> {
        let [u, v] = self.sides;
        let side = ray.direction.cross(v);
        let area = u.dot(side);
        if area.abs() < 1e-12 {
            return None;
        }
        let away = ray.origin - self.corner;
        let first = away.dot(side) / area;
        let turned = away.cross(u);
        let second = ray.direction.dot(turned) / area;
        let distance = v.dot(turned) / area;
        let inside = first >= 0.0 && second >= 0.0 && first + second <= 1.0;
        (inside && distance > 0.0 && distance < most).then_some(distance)
    }
}

impl Solid {
    fn new(desc: &SceneDesc, store: &AssetStore, suns: &[Vec3]) -> Result<Self> {
        let colors: Result<Vec<Option<Vec3>>> = desc
            .materials
            .iter()
            .map(|material| stops(material).then(|| color(material, store)).transpose())
            .collect();
        let colors = colors?;
        let mut facets = Vec::new();
        let still = desc
            .instances
            .iter()
            .filter(|instance| instance.motion == Motion::Still && instance.visibility == Visibility::Solid);
        for instance in still {
            let Some(mesh) = desc.meshes.get(instance.mesh.0) else {
                continue;
            };
            let turn = instance.transform.matrix3.inverse().transpose();
            for (material, part) in &mesh.parts {
                let Some(color) = colors.get(material.0).copied().unwrap_or(Some(PLAIN)) else {
                    continue;
                };
                for triangle in part.indices.as_chunks::<3>().0 {
                    let corners = triangle.map(|corner| part.vertices[corner as usize]);
                    let [a, b, c] =
                        corners.map(|corner| instance.transform.transform_point3(corner.position.into()));
                    let smooth: Vec3 = corners
                        .iter()
                        .map(|corner| Vec3::from(decode_normal(corner.normal)))
                        .sum();
                    let normal = (b - a).cross(c - a).normalize_or_zero();
                    if normal == Vec3::ZERO {
                        continue;
                    }
                    let turned = normal.dot(turn * smooth) < 0.0;
                    facets.push(Facet {
                        corner: a,
                        sides: [b - a, c - a],
                        normal: if turned { -normal } else { normal },
                        color: color.clamp(Vec3::ZERO, Vec3::splat(0.95)),
                    });
                }
            }
            if facets.len() > MOST_TRIANGLES {
                return Err(Error::new(
                    "light.triangles",
                    "more than 8 million triangles to bake",
                ));
            }
        }
        let bounds = |facet: &Facet| {
            let corners = [
                facet.corner,
                facet.corner + facet.sides[0],
                facet.corner + facet.sides[1],
            ];
            Aabb {
                min: corners.iter().copied().fold(Vec3::INFINITY, Vec3::min) - 1e-4,
                max: corners.iter().copied().fold(Vec3::NEG_INFINITY, Vec3::max) + 1e-4,
            }
        };
        let tree = Bvh::build(&facets.iter().map(bounds).collect::<Vec<_>>());
        let old = desc.lights.iter().map(|light| Lamp {
            position: light.position.into(),
            radius: light.radius,
            color: light.color.into(),
            night_only: true,
            ..Lamp::default()
        });
        let shines = old.chain(desc.lamps.iter().copied()).map(|lamp| Shine {
            lamp,
            layer: if lamp.night_only { NIGHT_LAMPS } else { LAMPS },
        });
        Ok(Self {
            shines: shines.collect(),
            facets,
            tree,
            suns: suns.to_vec(),
        })
    }

    fn cast(&self, origin: Vec3, way: Vec3, most: f32) -> Option<(f32, &Facet)> {
        let ray = Ray::new(origin, way);
        let cross = |facet: u32, most: f32| self.facets[facet as usize].cross(&ray, most);
        let hit = self.tree.raycast(&ray, most, cross)?;
        Some((hit.distance, &self.facets[hit.item as usize]))
    }

    fn direct(&self, place: Vec3, normal: Vec3, mut visit: impl FnMut(usize, Vec3)) {
        for (slot, sun) in self.suns.iter().enumerate() {
            let facing = sun.dot(normal);
            if facing > 0.0 && self.cast(place, *sun, FAR).is_none() {
                visit(SUNS + slot, Vec3::splat(facing));
            }
        }
        for Shine { lamp, layer } in &self.shines {
            let way = lamp.position - place;
            let squared = way.length_squared().max(0.05);
            let ratio = squared / (lamp.radius * lamp.radius);
            let window = (1.0 - ratio * ratio).max(0.0);
            let toward = way / squared.sqrt();
            let facing = toward.dot(normal).max(0.0);
            let share = facing * window * window * lamp.toward(-toward) / (squared + 0.3);
            let light = lamp.color * share;
            let free = squared.sqrt() - lamp.clearance.max(LIFT);
            if light.max_element() > 1e-6 && (free <= 0.0 || self.cast(place, toward, free).is_none()) {
                visit(*layer, light);
            }
        }
    }

    fn walls(&self, place: Vec3, cell: f32) -> u32 {
        let ways = [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z];
        walls_of(ways.map(|way| {
            self.cast(place, way, cell)
                .map_or(1.0, |(distance, _)| distance / cell * 0.99)
        }))
    }

    fn first(&self, place: Vec3, ways: &[Vec3], cell: f32, layers: usize) -> Found {
        let mut sums = vec![Sum::default(); layers];
        let (mut blind, mut open) = (0, 0);
        for way in ways {
            let Some((distance, facet)) = self.cast(place, *way, FAR) else {
                open += u32::from(way.y > 0.0);
                let share = if way.y > 0.0 { 1.0 } else { GROUND };
                sums[SKY].add(Vec3::splat(share), *way);
                continue;
            };
            if facet.normal.dot(*way) > 0.0 {
                blind += 1;
                continue;
            }
            let spot = place + *way * distance + facet.normal * LIFT;
            self.direct(spot, facet.normal, |layer, light| {
                sums[layer].add(light * facet.color, *way);
            });
        }
        let walls = if blind as f32 > ways.len() as f32 * BLIND {
            0
        } else {
            self.walls(place, cell)
        };
        Found {
            open: (open as f32 / ways.len() as f32 * 2.0).min(1.0),
            walls,
            sums,
        }
    }

    fn again(&self, light: &BakedLight, before: &[Glow], index: usize, ways: &[Vec3], sums: &mut [Sum]) {
        let place = light.position(index);
        for way in ways {
            let Some((distance, facet)) = self.cast(place, *way, FAR) else {
                continue;
            };
            if facet.normal.dot(*way) > 0.0 {
                continue;
            }
            let corners = light.corners(place + *way * distance, facet.normal);
            if corners.inside <= 0.0 {
                continue;
            }
            for (layer, sum) in sums.iter_mut().enumerate() {
                let mut seen = Vec3::ZERO;
                for (probe, share) in corners.probes {
                    seen += before[probe * light.layers.len() + layer].facing(facet.normal) * share;
                }
                sum.add(seen * facet.color * corners.inside, *way);
            }
        }
    }
}

fn sphere(count: u32) -> Vec<Vec3> {
    let golden = std::f32::consts::PI * (3.0 - 5.0f32.sqrt());
    let way = |ray: u32| {
        let y = 1.0 - (ray as f32 + 0.5) / count as f32 * 2.0;
        let (sin, cos) = (ray as f32 * golden).sin_cos();
        let wide = (1.0 - y * y).sqrt();
        Vec3::new(cos * wide, y, sin * wide)
    };
    (0..count).map(way).collect()
}

fn spread<T: Send>(count: usize, threads: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let done = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let first = next.fetch_add(BATCH, Ordering::Relaxed);
                    if first >= count {
                        break;
                    }
                    let part: Vec<T> = (first..(first + BATCH).min(count)).map(&work).collect();
                    done.lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push((first, part));
                }
            });
        }
    });
    let mut done = done.into_inner().unwrap_or_else(PoisonError::into_inner);
    done.sort_unstable_by_key(|(first, _)| *first);
    done.into_iter().flat_map(|(_, part)| part).collect()
}

fn fill_blind(light: &BakedLight, glows: &mut [Glow]) {
    let layers = light.layers.len();
    let mut known: Vec<bool> = light.walls.iter().map(|walls| *walls != 0).collect();
    for _ in 0..SPREADS {
        let before = known.clone();
        for index in 0..known.len() {
            if before[index] {
                continue;
            }
            let probe = light.probe(index).as_ivec3();
            let mut near = Vec::with_capacity(6);
            for (axis, step) in [(0, -1), (0, 1), (1, -1), (1, 1), (2, -1), (2, 1)] {
                let mut other = probe;
                other[axis] += step;
                if other.min_element() >= 0 && other.as_uvec3().cmplt(light.size).all() {
                    near.push(light.index(other.as_uvec3()));
                }
            }
            near.retain(|other| before[*other]);
            if near.is_empty() {
                continue;
            }
            for layer in 0..layers {
                let mut mean = Glow::default();
                for other in &near {
                    let glow = glows[other * layers + layer];
                    mean.color += glow.color / near.len() as f32;
                    mean.toward += glow.toward / near.len() as f32;
                }
                glows[index * layers + layer] = mean;
            }
            known[index] = true;
        }
    }
}

pub fn bake(scene: &SceneDesc, store: &AssetStore, desc: &BakeDesc) -> Result<BakedLight> {
    let extent = (desc.high - desc.low) / desc.cell;
    if !extent.is_finite() || extent.min_element() <= 0.0 || extent.max_element() > 2048.0 {
        return Err(Error::new("light.size", "the box to bake is empty or too large"));
    }
    let size: UVec3 = extent.ceil().as_uvec3() + 1;
    let suns: Vec<Vec3> = desc.suns.iter().map(|sun| sun.normalize_or(Vec3::Y)).collect();
    let mut light = BakedLight::empty(desc.low, desc.cell, size, suns)?;
    let solid = Solid::new(scene, store, &light.suns)?;
    let (layers, count) = (light.layers.len(), light.probes());
    let ways = sphere(desc.rays.clamp(16, 8192));
    let all = std::thread::available_parallelism().map_or(1, usize::from);
    let threads = if desc.threads == 0 { all } else { desc.threads };
    let share = 1.0 / ways.len() as f32;
    let first = spread(count, threads, |index| {
        solid.first(light.position(index), &ways, desc.cell, layers)
    });
    light.walls = first.iter().map(|found| found.walls).collect();
    let glow = |sum: &Sum| {
        let sum = Sum {
            color: sum.color * share,
            toward: sum.toward * share,
        };
        sum.glow()
    };
    let mut glows: Vec<Glow> = first
        .iter()
        .flat_map(|found| found.sums.iter().map(glow))
        .collect();
    fill_blind(&light, &mut glows);
    for _ in 1..desc.bounces.clamp(1, 16) {
        let next = spread(count, threads, |index| {
            let mut sums = first[index].sums.clone();
            if light.walls[index] != 0 {
                solid.again(&light, &glows, index, &ways, &mut sums);
            }
            sums
        });
        glows = next.iter().flatten().map(glow).collect();
        fill_blind(&light, &mut glows);
    }
    for (index, glows) in glows.chunks_exact(layers).enumerate() {
        for (layer, glow) in light.layers.iter_mut().zip(glows) {
            layer[index] = glow.pack();
        }
        light.layers[SKY][index][7] = (first[index].open * 255.0) as u8;
    }
    Ok(light)
}

#[cfg(test)]
#[path = "baking/tests.rs"]
mod tests;
