use crate::brush::Brush;
use crate::chunk::{Grain, between, home, place, slot};
use crate::net::{Grid, net};
use crate::soil::{Moved, Soil};
use std::collections::{BTreeMap, VecDeque};
use thrust_asset::Mesh;
use thrust_core::math::{DVec3, IVec3, Vec3};
use thrust_core::{QuickMap, Result};

const TURN: usize = 64;
const LARGEST_BOX: i64 = 1 << 21;
const SIDES: [IVec3; 6] = [
    IVec3::X,
    IVec3::NEG_X,
    IVec3::Y,
    IVec3::NEG_Y,
    IVec3::Z,
    IVec3::NEG_Z,
];

pub struct Loose {
    pub center: DVec3,
    pub parts: Vec<(u8, Mesh)>,
    pub moved: Moved,
}

impl Loose {
    pub fn points(&self) -> impl Iterator<Item = Vec3> + Clone + '_ {
        let vertices = self.parts.iter().flat_map(|(_, mesh)| &mesh.vertices);
        vertices.map(|vertex| Vec3::from(vertex.position))
    }
}

#[derive(Default)]
struct Group {
    joined: Option<usize>,
    edge: VecDeque<IVec3>,
    count: usize,
}

struct Search<'a> {
    soil: &'a Soil,
    owners: QuickMap<IVec3, usize>,
    groups: Vec<Group>,
    most: usize,
}

impl Search<'_> {
    fn root(&self, mut group: usize) -> usize {
        while let Some(next) = self.groups[group].joined {
            group = next;
        }
        group
    }

    fn is_open(&self, group: usize) -> bool {
        let group = &self.groups[group];
        group.joined.is_none() && !group.edge.is_empty() && group.count <= self.most
    }

    fn is_held(&self, group: usize) -> bool {
        self.groups[group].count > self.most
    }

    fn join(&mut self, first: usize, second: usize) {
        let (first, second) = (self.root(first), self.root(second));
        if first == second {
            return;
        }
        let is_larger = self.groups[first].count >= self.groups[second].count;
        let (own, other) = if is_larger {
            (first, second)
        } else {
            (second, first)
        };
        let edge = std::mem::take(&mut self.groups[other].edge);
        self.groups[other].joined = Some(own);
        self.groups[own].count += self.groups[other].count;
        self.groups[own].edge.extend(edge);
    }

    fn step(&mut self, group: usize) {
        let Some(voxel) = self.groups[group].edge.pop_front() else {
            return;
        };
        for side in SIDES {
            let next = voxel + side;
            match self.owners.get(&next) {
                Some(owner) => self.join(group, *owner),
                None if self.soil.grain(next).is_solid() => {
                    let own = self.root(group);
                    self.owners.insert(next, own);
                    self.groups[own].count += 1;
                    self.groups[own].edge.push_back(next);
                }
                None => {}
            }
        }
    }

    fn run(&mut self) -> Vec<Vec<IVec3>> {
        loop {
            let open: Vec<usize> = (0..self.groups.len())
                .filter(|group| self.is_open(*group))
                .collect();
            let held = (0..self.groups.len()).any(|group| self.is_held(group));
            if open.len() + usize::from(held) <= 1 {
                break;
            }
            for group in open {
                for _ in 0..TURN {
                    if self.is_open(group) {
                        self.step(group);
                    }
                }
            }
        }
        let mut pieces = BTreeMap::<usize, Vec<IVec3>>::new();
        for (voxel, owner) in &self.owners {
            let root = self.root(*owner);
            if self.groups[root].edge.is_empty() && !self.is_held(root) {
                pieces.entry(root).or_default().push(*voxel);
            }
        }
        let mut pieces: Vec<_> = pieces.into_values().collect();
        for piece in &mut pieces {
            piece.sort_unstable_by_key(|voxel| voxel.to_array());
        }
        pieces
    }
}

impl Soil {
    pub fn loosen(&mut self, brush: &Brush, most: usize) -> Result<Vec<Loose>> {
        let size = self.desc.size;
        let [low, high] = brush.bounds();
        let low = (low / f64::from(size)).floor().as_ivec3() - 2;
        let high = (high / f64::from(size)).ceil().as_ivec3() + 2;
        let mut search = Search {
            soil: self,
            owners: QuickMap::default(),
            groups: Vec::new(),
            most,
        };
        for voxel in between(low, high) {
            let far = brush.distance(place(voxel, size)) / size;
            if far >= 2.0 || !search.soil.grain(voxel).is_solid() {
                continue;
            }
            let own = search.groups.len();
            search.owners.insert(voxel, own);
            search.groups.push(Group {
                joined: None,
                edge: VecDeque::from([voxel]),
                count: 1,
            });
            for axis in IVec3::AXES {
                if let Some(owner) = search.owners.get(&(voxel - axis)) {
                    search.join(own, *owner);
                }
            }
        }
        let pieces = search.run();
        let mut loose = Vec::new();
        for piece in pieces {
            if let Some(cut) = self.shape(&piece) {
                self.cut(&piece)?;
                loose.push(cut);
            }
        }
        Ok(loose)
    }

    fn shape(&self, piece: &[IVec3]) -> Option<Loose> {
        let low = piece.iter().fold(IVec3::MAX, |low, voxel| low.min(*voxel)) - 2;
        let high = piece.iter().fold(IVec3::MIN, |high, voxel| high.max(*voxel)) + 1;
        let span = high - low + 1;
        if span.as_i64vec3().element_product() > LARGEST_BOX {
            return None;
        }
        let mut grains: Vec<Grain> = between(low, high)
            .map(|voxel| {
                let mut grain = self.grain(voxel);
                if grain.is_solid() {
                    grain.set(1.0);
                }
                grain
            })
            .collect();
        let mut counts = Moved::default();
        for voxel in piece {
            let at = *voxel - low;
            let grain = self.grain(*voxel);
            counts.count(grain.kind, 1.0);
            grains[(at.x + span.x * (at.y + span.y * at.z)) as usize] = grain;
        }
        let corner = place(low + 1, self.desc.size);
        let (mut parts, _) = net(&Grid {
            grains: &grains,
            span,
            margin: 0,
            size: self.desc.size,
            corner,
            look: self.desc.look,
            finer: None,
        });
        let (mut volume, mut center) = (0.0, Vec3::ZERO);
        for (_, mesh) in &parts {
            let (triangles, _) = mesh.indices.as_chunks::<3>();
            for triangle in triangles {
                let [a, b, c] = triangle.map(|index| Vec3::from(mesh.vertices[index as usize].position));
                let part = a.dot(b.cross(c)) / 6.0;
                volume += part;
                center += (a + b + c) * 0.25 * part;
            }
        }
        if volume <= 0.0 {
            return None;
        }
        let center = center / volume;
        for vertex in parts.iter_mut().flat_map(|(_, mesh)| &mut mesh.vertices) {
            vertex.position = (Vec3::from(vertex.position) - center).to_array();
        }
        let share = volume / counts.total();
        counts.volumes.iter_mut().for_each(|(_, count)| *count *= share);
        Some(Loose {
            center: corner + center.as_dvec3(),
            parts,
            moved: counts,
        })
    }

    fn cut(&mut self, piece: &[IVec3]) -> Result<()> {
        let mut chunks = BTreeMap::<[i32; 3], Vec<IVec3>>::new();
        for voxel in piece {
            chunks.entry(home(*voxel).to_array()).or_default().push(*voxel);
        }
        let mut fresh = Vec::with_capacity(chunks.len());
        for (key, voxels) in chunks {
            let mut chunk = self.chunk(IVec3::from_array(key));
            for voxel in voxels {
                let grain = &mut chunk[slot(voxel)];
                grain.set(grain.voxels().abs().max(1.0));
            }
            fresh.push((IVec3::from_array(key), chunk));
        }
        self.replace(fresh)?;
        let low = piece.iter().fold(IVec3::MAX, |low, voxel| low.min(*voxel));
        let high = piece.iter().fold(IVec3::MIN, |high, voxel| high.max(*voxel));
        self.renew(low, high);
        Ok(())
    }
}
