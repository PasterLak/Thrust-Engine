#[cfg(test)]
mod tests;

use crate::simplify::compact;
use crate::{Mesh, Vertex, decode_normal, encode_normal};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use thrust_core::bytemuck::{self, Pod, Zeroable};
use thrust_core::math::Vec3;
use thrust_core::{Error, Result, parallel};

const MAGIC: [u32; 2] = [0x5643_5254, 1];
const NONE: u32 = u32::MAX;
const MEETING: u32 = u32::MAX - 1;
const CORNERS: usize = 128;
const TRIANGLES: usize = 128;
const PER_PATCH: usize = 16;
const PER_GROUP: usize = 4;
const SMALLEST: usize = 128 * 3;
const WORTH: f32 = 0.85;
const GRID: f32 = 1.0 / (1 << 18) as f32;

#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[repr(C)]
pub struct CarvedGroup {
    pub center: [f32; 3],
    pub radius: f32,
    pub error: f32,
    pub first: u32,
    pub count: u32,
    pub triangles: u32,
    start: u64,
    bytes: u64,
}

#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[repr(C)]
pub struct CarvedPatch {
    pub finer: u32,
    vertices: u16,
    pub material: u16,
    indices: u32,
    vertex_bytes: u32,
    index_bytes: u32,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct Header {
    magic: [u32; 2],
    groups: u32,
    patches: u32,
    triangles: u64,
}

pub struct Carving {
    groups: Vec<CarvedGroup>,
    patches: Vec<CarvedPatch>,
    coarser: Vec<Vec<u32>>,
    triangles: u64,
    path: PathBuf,
    start: u64,
}

impl CarvedPatch {
    pub fn triangles(&self) -> usize {
        self.indices as usize / 3
    }
}

struct Piece {
    indices: Vec<u32>,
    finer: u32,
    material: u16,
}

#[derive(Default)]
struct Builder {
    groups: Vec<CarvedGroup>,
    patches: Vec<CarvedPatch>,
    data: Vec<u8>,
}

fn failed(what: &'static str) -> impl Fn(meshopt::Error) -> Error {
    move |error| Error::new("asset.carving", format!("{what}: {error}"))
}

fn snap(mesh: &mut Mesh) {
    let far = mesh.vertices.iter().flat_map(|vertex| vertex.position);
    let far = far.fold(0.0, |far: f32, value| far.max(value.abs()));
    let step = (far * GRID).max(f32::MIN_POSITIVE).log2().ceil().exp2();
    for vertex in &mut mesh.vertices {
        vertex.position = vertex.position.map(|value| (value / step).round() * step + 0.0);
    }
}

fn weld(mesh: &Mesh) -> Vec<u32> {
    let mut first: HashMap<[u32; 3], u32> = HashMap::with_capacity(mesh.vertices.len());
    let places = mesh.vertices.iter().zip(0..);
    places
        .map(|(vertex, index)| *first.entry(vertex.position.map(f32::to_bits)).or_insert(index))
        .collect()
}

fn sides(mesh: &Mesh) -> Vec<u32> {
    let mut first: HashMap<[u32; 4], u32> = HashMap::with_capacity(mesh.vertices.len());
    let sides = mesh.vertices.iter().zip(0..).map(|(vertex, index)| {
        let [x, y, z] = vertex.position.map(f32::to_bits);
        *first.entry([x, y, z, vertex.normal]).or_insert(index)
    });
    sides.collect()
}

fn smooth(mesh: &mut Mesh, pieces: &[Piece], sides: &[u32]) {
    let mut sums = vec![Vec3::ZERO; mesh.vertices.len()];
    let corners = || pieces.iter().flat_map(|piece| piece.indices.as_chunks::<3>().0);
    for triangle in corners() {
        let known = triangle.map(|corner| mesh.vertices[corner as usize]);
        let [a, b, c] = known.map(|vertex| Vec3::from(vertex.position));
        let normal = (b - a).cross(c - a);
        let before: Vec3 = known
            .iter()
            .map(|vertex| Vec3::from(decode_normal(vertex.normal)))
            .sum();
        let normal = if normal.dot(before) < 0.0 { -normal } else { normal };
        for corner in triangle {
            sums[sides[*corner as usize] as usize] += normal;
        }
    }
    for corner in corners().flatten() {
        if let Some(normal) = sums[sides[*corner as usize] as usize].try_normalize() {
            mesh.vertices[*corner as usize].normal = encode_normal(normal.to_array());
        }
    }
}

fn gather<T>(items: Vec<T>, owners: &[u32], count: usize) -> Vec<Vec<T>> {
    let mut groups: Vec<Vec<T>> = (0..count).map(|_| Vec::new()).collect();
    for (item, owner) in items.into_iter().zip(owners) {
        groups[*owner as usize].push(item);
    }
    groups.retain(|group| !group.is_empty());
    groups
}

fn partition<'a>(lists: impl Iterator<Item = &'a [u32]>, welded: &[u32], size: usize) -> (Vec<u32>, usize) {
    let mut corners = Vec::new();
    let mut counts = Vec::new();
    for list in lists {
        let start = corners.len();
        corners.extend(list.iter().map(|index| welded[*index as usize]));
        corners[start..].sort_unstable();
        let mut kept = start;
        for index in start..corners.len() {
            if index == start || corners[index] != corners[kept - 1] {
                corners[kept] = corners[index];
                kept += 1;
            }
        }
        corners.truncate(kept);
        counts.push((kept - start) as u32);
    }
    let mut owners = vec![0; counts.len()];
    let count = meshopt::partition_clusters(&mut owners, &corners, &counts, welded.len(), size);
    (owners, count)
}

fn ranks(values: impl Iterator<Item = u32> + Clone) -> (Vec<u32>, Vec<u32>) {
    let mut unique: Vec<u32> = values.clone().collect();
    unique.sort_unstable();
    unique.dedup();
    let rank = |value: u32| unique.partition_point(|known| *known < value) as u32;
    let ranks = values.map(rank).collect();
    (ranks, unique)
}

fn part_of(mesh: &Mesh, indices: impl Iterator<Item = u32> + Clone) -> (Mesh, Vec<u32>) {
    let (indices, sources) = ranks(indices);
    let vertices = sources
        .iter()
        .map(|source| mesh.vertices[*source as usize])
        .collect();
    (Mesh { vertices, indices }, sources)
}

fn adapter(mesh: &Mesh) -> Result<meshopt::VertexDataAdapter<'_>> {
    let data = bytemuck::cast_slice(&mesh.vertices);
    meshopt::VertexDataAdapter::new(data, size_of::<Vertex>(), 0).map_err(failed("positions"))
}

type Cuts = Vec<(Vec<u32>, u16)>;

fn split(mesh: &Mesh, welded: &[u32], materials: &[u16]) -> Result<Cuts> {
    let (own, _) = ranks(
        mesh.indices
            .iter()
            .map(|corner| u32::from(materials[*corner as usize])),
    );
    let count = own.iter().max().map_or(0, |last| *last as usize + 1);
    let mut lists = vec![Vec::new(); count];
    for (corner, own) in mesh.indices.iter().zip(own) {
        lists[own as usize].push(*corner);
    }
    let mut cuts = Vec::new();
    for list in lists {
        let material = materials[list[0] as usize];
        let pieces = patches_of(mesh, list, welded)?;
        cuts.extend(pieces.into_iter().map(|piece| (piece, material)));
    }
    Ok(cuts)
}

fn patches_of(mesh: &Mesh, indices: Vec<u32>, welded: &[u32]) -> Result<Vec<Vec<u32>>> {
    if indices.len() <= PER_PATCH * TRIANGLES * 3 {
        return Ok(vec![indices]);
    }
    let meshlets = meshopt::build_meshlets(&indices, &adapter(mesh)?, CORNERS, TRIANGLES, 0.0);
    let (owners, count) = partition(meshlets.iter().map(|meshlet| meshlet.vertices), welded, PER_PATCH);
    let mut pieces = vec![Vec::new(); count];
    for (meshlet, owner) in meshlets.iter().zip(owners) {
        let corners = meshlet
            .triangles
            .iter()
            .map(|corner| meshlet.vertices[*corner as usize]);
        pieces[owner as usize].extend(corners);
    }
    pieces.retain(|piece| !piece.is_empty());
    Ok(pieces)
}

fn reduce(
    mesh: &Mesh,
    (welded, materials): (&[u32], &[u16]),
    locks: &[bool],
    group: &[Piece],
) -> Result<Option<(Cuts, f32)>> {
    let merged = group.iter().flat_map(|piece| &piece.indices).copied();
    let (mut part, sources) = part_of(mesh, merged);
    let locks: Vec<bool> = sources.iter().map(|source| locks[*source as usize]).collect();
    let before = part.indices.len();
    let mut error = 0.0;
    part.indices = meshopt::simplify_with_locks(
        &part.indices,
        &adapter(&part)?,
        &locks,
        before / 6 * 3,
        f32::MAX,
        meshopt::SimplifyOptions::ErrorAbsolute,
        Some(&mut error),
    );
    if part.indices.is_empty() || part.indices.len() as f32 > before as f32 * WORTH {
        return Ok(None);
    }
    let (welded, _) = ranks(sources.iter().map(|source| welded[*source as usize]));
    let materials: Vec<u16> = sources.iter().map(|source| materials[*source as usize]).collect();
    let mut pieces = split(&part, &welded, &materials)?;
    for index in pieces.iter_mut().flat_map(|(piece, _)| piece) {
        *index = sources[*index as usize];
    }
    Ok(Some((pieces, error)))
}

fn sphere(mesh: &Mesh, pieces: &[Piece], known: &[CarvedGroup]) -> (Vec3, f32) {
    let corners = || {
        let indices = pieces.iter().flat_map(|piece| &piece.indices);
        indices.map(|index| Vec3::from(mesh.vertices[*index as usize].position))
    };
    let low = corners().fold(Vec3::MAX, Vec3::min);
    let high = corners().fold(Vec3::MIN, Vec3::max);
    let center = (low + high) / 2.0;
    let own = corners().fold(0.0, |far: f32, corner| far.max(corner.distance(center)));
    let finer = pieces.iter().filter_map(|piece| known.get(piece.finer as usize));
    let radius = finer.fold(own, |far, group| {
        far.max(Vec3::from(group.center).distance(center) + group.radius)
    });
    (center, radius * 1.0001)
}

impl Builder {
    fn close(&mut self, mesh: &Mesh, pieces: &[Piece], error: f32) -> Result<u32> {
        let (center, radius) = sphere(mesh, pieces, &self.groups);
        let first = self.patches.len() as u32;
        let start = self.data.len() as u64;
        let encoded = parallel::map(pieces, |piece| {
            let (mut part, _) = part_of(mesh, piece.indices.iter().copied());
            meshopt::optimize_vertex_cache_in_place(&mut part.indices, part.vertices.len());
            let part = compact(&part, &part.indices);
            let corners = meshopt::encode_index_buffer(&part.indices, part.vertices.len());
            let vertices = meshopt::encode_vertex_buffer(&part.vertices);
            Ok((
                u16::try_from(part.vertices.len()).map_err(Error::wrap("asset.carving", "a patch"))?,
                corners.map_err(failed("indices"))?,
                vertices.map_err(failed("vertices"))?,
            ))
        })?;
        for (piece, (count, corners, vertices)) in pieces.iter().zip(encoded) {
            self.patches.push(CarvedPatch {
                finer: piece.finer,
                vertices: count,
                material: piece.material,
                indices: piece.indices.len() as u32,
                vertex_bytes: vertices.len() as u32,
                index_bytes: corners.len() as u32,
            });
            self.data.extend(vertices);
            self.data.extend(corners);
        }
        self.groups.push(CarvedGroup {
            center: center.to_array(),
            radius,
            error,
            first,
            count: pieces.len() as u32,
            triangles: pieces.iter().map(|piece| piece.indices.len() as u32 / 3).sum(),
            start,
            bytes: self.data.len() as u64 - start,
        });
        Ok(self.groups.len() as u32 - 1)
    }
}

pub fn carve(mesh: Mesh) -> Result<Vec<u8>> {
    carve_parts(vec![mesh])
}

pub fn carve_parts(parts: Vec<Mesh>) -> Result<Vec<u8>> {
    let (mut mesh, mut materials) = (Mesh::default(), Vec::new());
    for (index, part) in parts.into_iter().enumerate() {
        part.check()?;
        let material = u16::try_from(index).map_err(Error::wrap("asset.carving", "too many parts"))?;
        let start = mesh.vertices.len() as u32;
        materials.extend(part.vertices.iter().map(|_| material));
        mesh.vertices.extend(part.vertices);
        mesh.indices
            .extend(part.indices.iter().map(|corner| corner + start));
    }
    if mesh.indices.is_empty() {
        return Err(Error::new("asset.carving", "the mesh has no triangles"));
    }
    snap(&mut mesh);
    let welded = weld(&mesh);
    let sides = sides(&mesh);
    let mut builder = Builder::default();
    let mut roots = Vec::new();
    let mut pieces: Vec<Piece> = split(&mesh, &welded, &materials)?
        .into_iter()
        .map(|(indices, material)| Piece {
            indices,
            finer: NONE,
            material,
        })
        .collect();
    let kinds = ranks(pieces.iter().map(|piece| u32::from(piece.material)))
        .1
        .len();
    let small = |piece: &Piece| piece.indices.len() <= SMALLEST;
    while pieces.len() > kinds || !pieces.iter().all(small) {
        let lists = pieces.iter().map(|piece| piece.indices.as_slice());
        let (owners, count) = partition(lists, &welded, PER_GROUP);
        let groups = gather(pieces, &owners, count);
        let mut holders = vec![NONE; mesh.vertices.len()];
        for (index, group) in groups.iter().enumerate() {
            for corner in group.iter().flat_map(|piece| &piece.indices) {
                let holder = &mut holders[welded[*corner as usize] as usize];
                *holder = match *holder {
                    NONE => index as u32,
                    own if own == index as u32 => own,
                    _ => MEETING,
                };
            }
        }
        let locks: Vec<bool> = welded
            .iter()
            .map(|own| holders[*own as usize] == MEETING)
            .collect();
        let reduced = parallel::map(&groups, |group| {
            reduce(&mesh, (&welded, &materials), &locks, group)
        })?;
        pieces = Vec::new();
        for (group, coarse) in groups.into_iter().zip(reduced) {
            let Some((coarse, error)) = coarse else {
                roots.extend(group);
                continue;
            };
            let finer = group
                .iter()
                .filter_map(|piece| builder.groups.get(piece.finer as usize));
            let error =
                finer.fold(0.0, |most: f32, group| most.max(group.error)) + error.max(f32::MIN_POSITIVE);
            let own = builder.close(&mesh, &group, error)?;
            pieces.extend(coarse.into_iter().map(|(indices, material)| Piece {
                indices,
                finer: own,
                material,
            }));
        }
        smooth(&mut mesh, &pieces, &sides);
    }
    roots.extend(pieces);
    builder.close(&mesh, &roots, f32::INFINITY)?;
    let header = Header {
        magic: MAGIC,
        groups: builder.groups.len() as u32,
        patches: builder.patches.len() as u32,
        triangles: mesh.indices.len() as u64 / 3,
    };
    let mut output = bytemuck::bytes_of(&header).to_vec();
    output.extend_from_slice(bytemuck::cast_slice(&builder.groups));
    output.extend_from_slice(bytemuck::cast_slice(&builder.patches));
    output.append(&mut builder.data);
    Ok(output)
}

fn items<T: Pod>(file: &mut File, count: usize) -> std::io::Result<Vec<T>> {
    let mut items = vec![T::zeroed(); count];
    file.read_exact(bytemuck::cast_slice_mut(&mut items))?;
    Ok(items)
}

impl Carving {
    pub fn open(path: &Path) -> Result<Self> {
        let wrap = || Error::wrap("asset.carving", path.display());
        let mut file = File::open(path).map_err(wrap())?;
        let damaged = || Error::new("asset.carving", format!("{} is damaged", path.display()));
        let length = file.metadata().map_err(wrap())?.len();
        let header: Header = items(&mut file, 1).map_err(wrap())?[0];
        let tables = u64::from(header.groups) * size_of::<CarvedGroup>() as u64
            + u64::from(header.patches) * size_of::<CarvedPatch>() as u64;
        let start = size_of::<Header>() as u64 + tables;
        if header.magic != MAGIC || header.groups == 0 || start > length {
            return Err(damaged());
        }
        let groups: Vec<CarvedGroup> = items(&mut file, header.groups as usize).map_err(wrap())?;
        let patches: Vec<CarvedPatch> = items(&mut file, header.patches as usize).map_err(wrap())?;
        let mut coarser = vec![Vec::new(); groups.len()];
        for (index, group) in groups.iter().enumerate() {
            let last = group.first.checked_add(group.count).ok_or_else(damaged)?;
            let own = patches.get(group.first as usize..last as usize);
            for patch in own.ok_or_else(damaged)? {
                if u64::from(patch.indices) > u64::from(patch.index_bytes) * 3 {
                    return Err(damaged());
                }
                if patch.finer == NONE {
                    continue;
                }
                let above: &mut Vec<u32> = coarser.get_mut(patch.finer as usize).ok_or_else(damaged)?;
                if above.last() != Some(&(index as u32)) {
                    above.push(index as u32);
                }
            }
            let end = (start.checked_add(group.start)).and_then(|from| from.checked_add(group.bytes));
            if end.is_none_or(|end| end > length) {
                return Err(damaged());
            }
        }
        Ok(Self {
            groups,
            patches,
            coarser,
            triangles: header.triangles,
            path: path.to_path_buf(),
            start,
        })
    }

    pub const NONE: u32 = NONE;

    pub fn triangles(&self) -> u64 {
        self.triangles
    }

    pub fn root(&self) -> u32 {
        self.groups.len() as u32 - 1
    }

    pub fn group(&self, index: u32) -> &CarvedGroup {
        &self.groups[index as usize]
    }

    pub fn patches(&self, index: u32) -> &[CarvedPatch] {
        let group = self.group(index);
        &self.patches[group.first as usize..(group.first + group.count) as usize]
    }

    pub fn coarser(&self, index: u32) -> &[u32] {
        &self.coarser[index as usize]
    }

    pub fn read(&self, index: u32) -> Result<Vec<Mesh>> {
        let wrap = || Error::wrap("asset.carving", self.path.display());
        let group = self.group(index);
        let mut file = File::open(&self.path).map_err(wrap())?;
        file.seek(SeekFrom::Start(self.start + group.start))
            .map_err(wrap())?;
        let mut bytes = vec![0; group.bytes as usize];
        file.read_exact(&mut bytes).map_err(wrap())?;
        let mut rest = bytes.as_slice();
        let mut take = |count: u32| {
            let (part, left) = rest.split_at_checked(count as usize)?;
            rest = left;
            Some(part)
        };
        let short = || Error::new("asset.carving", "a group ends too early");
        let mut meshes = Vec::with_capacity(group.count as usize);
        for patch in self.patches(index) {
            let corners = take(patch.vertex_bytes).ok_or_else(short)?;
            let vertices = meshopt::decode_vertex_buffer(corners, usize::from(patch.vertices));
            let corners = take(patch.index_bytes).ok_or_else(short)?;
            let indices: Vec<u32> =
                meshopt::decode_index_buffer(corners, patch.indices as usize).map_err(failed("indices"))?;
            if indices.iter().any(|index| *index >= u32::from(patch.vertices)) {
                return Err(Error::new("asset.carving", "a patch is damaged"));
            }
            meshes.push(Mesh {
                vertices: vertices.map_err(failed("vertices"))?,
                indices,
            });
        }
        Ok(meshes)
    }
}
