use crate::backend::{Backend, Filter, Pixels, TextureLayout};
use std::collections::HashMap;
use std::iter::repeat_n;
use std::ops::Range;
use thrust_asset::{Influence, MorphDelta};
use thrust_core::math::{Affine3A, Vec3};
use thrust_core::{Error, Result, bytemuck};
use thrust_scene::{SceneDesc, Skin};

const COPIES: usize = 3;
const WIDTH: usize = 1024;
const MORPH_TEXELS: usize = 2;
const MORPHS: usize = 4;
const FIRST_GUISE: usize = 1 << (usize::BITS - 1);

pub struct Actor<'a> {
    pub bones: &'a mut [Affine3A],
    pub morphs: &'a mut [f32],
}

#[derive(Clone, Copy)]
pub(crate) struct SkinPlace {
    pub influences: u32,
    pub morphs: [i32; 4],
}

#[derive(Default)]
pub(crate) struct Rest {
    pub influences: Vec<Influence>,
    deltas: Vec<MorphDelta>,
    places: HashMap<(usize, usize), SkinPlace>,
}

struct Member {
    instance: usize,
    skin: usize,
    bones: Range<usize>,
    morphs: Range<usize>,
    texel: usize,
    sphere: (Vec3, f32),
    stale: usize,
}

struct SkinBounds {
    mesh: usize,
    bones: Vec<(Vec3, f32)>,
}

pub(crate) struct Actors<B: Backend> {
    members: Vec<Member>,
    bounds: Vec<SkinBounds>,
    bones: Vec<Affine3A>,
    morphs: Vec<f32>,
    texels: Vec<[f32; 4]>,
    maps: Vec<B::Texture>,
    deltas: B::Texture,
    copy: usize,
    guises: usize,
    fresh: usize,
}

impl Rest {
    pub fn new(desc: &SceneDesc) -> Result<Self> {
        let mut output = Self::default();
        for skin in &desc.skins {
            let broken = || {
                Error::new(
                    "raster.scene",
                    format!("the skin of mesh {} does not fit", skin.mesh),
                )
            };
            let mesh = desc.meshes.get(skin.mesh).ok_or_else(broken)?;
            if mesh.parts.len() != skin.parts.len() {
                return Err(broken());
            }
            for (number, (part, (_, mesh))) in skin.parts.iter().zip(&mesh.parts).enumerate() {
                let count = mesh.vertices.len();
                let whole = part.influences.len() == count
                    && part.morphs.iter().all(|morph| morph.len() == count)
                    && part
                        .influences
                        .iter()
                        .all(|influence| influence.binds.iter().all(|bind| usize::from(*bind) < skin.bones));
                if !whole {
                    return Err(broken());
                }
                let place = SkinPlace {
                    influences: output.influences.len() as u32,
                    morphs: [
                        output.deltas.len() as i32,
                        count as i32,
                        part.first_morph as i32,
                        part.morphs.len() as i32,
                    ],
                };
                output.influences.extend_from_slice(&part.influences);
                output.deltas.extend(part.morphs.iter().flatten());
                output.places.insert((skin.mesh, number), place);
            }
        }
        Ok(output)
    }

    pub fn part(&self, mesh: usize, part: usize) -> Option<SkinPlace> {
        self.places.get(&(mesh, part)).copied()
    }
}

fn rows(texels: usize) -> usize {
    texels.div_ceil(WIDTH).max(1)
}

fn map<B: Backend>(device: &B, texels: usize, data: Option<&[u8]>) -> Result<B::Texture> {
    let size = [WIDTH as u32, rows(texels) as u32];
    if size[1] > device.limits().largest_texture {
        return Err(Error::new("raster.limit", "too many bones or morph targets"));
    }
    device.texture(TextureLayout::plain(Pixels::Rows, size, Filter::Exact, data))
}

fn bounds(desc: &SceneDesc, skin: &Skin) -> SkinBounds {
    let mut boxes = vec![(Vec3::INFINITY, Vec3::NEG_INFINITY); skin.bones];
    for (part, (_, mesh)) in skin.parts.iter().zip(&desc.meshes[skin.mesh].parts) {
        for (index, vertex) in mesh.vertices.iter().enumerate() {
            let shift = part
                .morphs
                .iter()
                .map(|morph| Vec3::from(morph[index].position).abs());
            let shift = shift.fold(Vec3::ZERO, |sum, shift| sum + shift);
            let influence = part.influences[index];
            for (bind, weight) in influence.binds.iter().zip(influence.weights) {
                if weight > 0 {
                    let (low, high) = &mut boxes[usize::from(*bind)];
                    *low = low.min(Vec3::from(vertex.position) - shift);
                    *high = high.max(Vec3::from(vertex.position) + shift);
                }
            }
        }
    }
    let spheres = boxes.into_iter().map(|(low, high)| {
        if low.x > high.x {
            (Vec3::ZERO, -1.0)
        } else {
            ((low + high) * 0.5, (high - low).length() * 0.5)
        }
    });
    SkinBounds {
        mesh: skin.mesh,
        bones: spheres.collect(),
    }
}

impl<B: Backend> Actors<B> {
    pub fn new(device: &B, desc: &SceneDesc, rest: &Rest) -> Result<Self> {
        let mut bytes = bytemuck::cast_slice::<_, u8>(&rest.deltas).to_vec();
        bytes.resize(rows(rest.deltas.len()) * WIDTH * 16, 0);
        let deltas = map(device, rest.deltas.len(), Some(&bytes))?;
        let mut output = Self {
            members: Vec::new(),
            bounds: desc.skins.iter().map(|skin| bounds(desc, skin)).collect(),
            bones: Vec::new(),
            morphs: Vec::new(),
            texels: Vec::new(),
            maps: Vec::new(),
            deltas,
            copy: 0,
            guises: 0,
            fresh: COPIES,
        };
        let mut texel = 0;
        let guises = desc
            .guises
            .iter()
            .flat_map(|room| repeat_n(room.mesh, room.count));
        let worn = desc.instances.iter().map(|instance| instance.mesh);
        for (index, mesh) in worn.enumerate().chain((FIRST_GUISE..).zip(guises)) {
            let Some(skin) = desc.skins.iter().position(|skin| skin.mesh == mesh) else {
                if index < FIRST_GUISE {
                    continue;
                }
                return Err(Error::new(
                    "raster.scene",
                    format!("a guise needs a skin for mesh {mesh}"),
                ));
            };
            let source = &desc.skins[skin];
            let (bone, morph) = (output.bones.len(), output.morphs.len());
            output.bones.resize(bone + source.bones, Affine3A::IDENTITY);
            output.morphs.resize(morph + source.morphs, 0.0);
            output.members.push(Member {
                instance: index,
                skin,
                bones: bone..bone + source.bones,
                morphs: morph..morph + source.morphs,
                texel,
                sphere: (Vec3::ZERO, 0.0),
                stale: COPIES,
            });
            output.guises += usize::from(index >= FIRST_GUISE);
            texel += source.bones * 3 + MORPH_TEXELS;
        }
        output.texels = vec![[0.0; 4]; rows(texel) * WIDTH];
        for _ in 0..COPIES {
            output.maps.push(map(device, texel, None)?);
        }
        Ok(output)
    }

    pub fn is_skinned(&self, mesh: usize) -> bool {
        self.bounds.iter().any(|bounds| bounds.mesh == mesh)
    }

    pub fn motion(&self, instance: usize) -> Option<[f32; 4]> {
        let member = self.member(instance)?;
        let morphs = member.texel + member.bones.len() * 3;
        Some([member.texel as f32, morphs as f32, 0.0, 0.0])
    }

    fn member(&self, instance: usize) -> Option<&Member> {
        let found = self
            .members
            .binary_search_by_key(&instance, |member| member.instance);
        found.ok().map(|index| &self.members[index])
    }

    pub fn guise_mesh(&self, guise: usize) -> Option<usize> {
        let first = self.members.len() - self.guises;
        let member = self.members.get(first + guise)?;
        Some(self.bounds[member.skin].mesh)
    }

    pub fn guise_motion(&self, guise: usize) -> Option<[f32; 4]> {
        self.motion(FIRST_GUISE + guise)
    }

    pub fn guise_sphere(&self, guise: usize) -> Option<(Vec3, f32)> {
        self.member(FIRST_GUISE + guise).map(|member| member.sphere)
    }

    pub fn guise(&mut self, guise: usize) -> Option<Actor<'_>> {
        self.actor(FIRST_GUISE + guise)
    }

    pub fn actor(&mut self, instance: usize) -> Option<Actor<'_>> {
        let found = self
            .members
            .binary_search_by_key(&instance, |member| member.instance);
        let member = &mut self.members[found.ok()?];
        member.stale = COPIES;
        self.fresh = COPIES;
        Some(Actor {
            bones: &mut self.bones[member.bones.clone()],
            morphs: &mut self.morphs[member.morphs.clone()],
        })
    }

    fn convert(&mut self, mut moved: impl FnMut(usize, Vec3, f32)) {
        for member in self.members.iter_mut().filter(|member| member.stale == COPIES) {
            let bones = &self.bones[member.bones.clone()];
            let texels = &mut self.texels[member.texel..][..bones.len() * 3 + MORPH_TEXELS];
            for (bone, rows) in bones.iter().zip(texels.chunks_mut(3)) {
                rows.copy_from_slice(&matrix_rows(bone));
            }
            let strongest = strongest(&self.morphs[member.morphs.clone()]);
            texels[bones.len() * 3..].copy_from_slice(&strongest);
            member.sphere = around(bones, &self.bounds[member.skin].bones);
            if member.instance < FIRST_GUISE {
                moved(member.instance, member.sphere.0, member.sphere.1);
            }
        }
    }

    fn send(&self, device: &B, rows: &Range<usize>) -> Result<()> {
        let texels = &self.texels[rows.start * WIDTH..rows.end * WIDTH];
        let place = [0, rows.start, WIDTH, rows.len()];
        device.write_texture(&self.maps[self.copy], 0, place, bytemuck::cast_slice(texels))
    }

    pub fn flush(&mut self, device: &B, moved: impl FnMut(usize, Vec3, f32)) -> Result<()> {
        if self.members.is_empty() || self.fresh == 0 {
            return Ok(());
        }
        self.convert(moved);
        self.fresh -= 1;
        self.copy = (self.copy + 1) % COPIES;
        let mut waiting = 0..0;
        for index in 0..self.members.len() {
            let member = &mut self.members[index];
            if member.stale == 0 {
                continue;
            }
            member.stale -= 1;
            let last = member.texel + member.bones.len() * 3 + MORPH_TEXELS;
            let rows = member.texel / WIDTH..last.div_ceil(WIDTH);
            if rows.start <= waiting.end && !waiting.is_empty() {
                waiting.end = waiting.end.max(rows.end);
                continue;
            }
            if !waiting.is_empty() {
                self.send(device, &waiting)?;
            }
            waiting = rows;
        }
        self.send(device, &waiting)
    }

    pub fn maps(&self) -> [&B::Texture; 2] {
        [&self.maps[self.copy], &self.deltas]
    }

    pub fn bytes(&self) -> usize {
        self.maps.iter().map(B::texture_bytes).sum::<usize>() + B::texture_bytes(&self.deltas)
    }

    pub fn delete(self, device: &B) {
        for map in self.maps {
            device.delete_texture(map);
        }
        device.delete_texture(self.deltas);
    }
}

pub(crate) fn matrix_rows(matrix: &Affine3A) -> [[f32; 4]; 3] {
    let (x, y, z, w) = (matrix.x_axis, matrix.y_axis, matrix.z_axis, matrix.translation);
    [[x.x, y.x, z.x, w.x], [x.y, y.y, z.y, w.y], [x.z, y.z, z.z, w.z]]
}

fn strongest(weights: &[f32]) -> [[f32; 4]; MORPH_TEXELS] {
    let mut chosen = [(0.0f32, 0.0f32); MORPHS];
    for (index, weight) in weights.iter().enumerate() {
        let mut entry = (index as f32, *weight);
        for slot in &mut chosen {
            if entry.1.abs() > slot.1.abs() {
                std::mem::swap(slot, &mut entry);
            }
        }
    }
    let [a, b, c, d] = chosen;
    [[a.0, a.1, b.0, b.1], [c.0, c.1, d.0, d.1]]
}

fn around(bones: &[Affine3A], rest: &[(Vec3, f32)]) -> (Vec3, f32) {
    let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
    for (bone, (center, radius)) in bones.iter().zip(rest) {
        if *radius >= 0.0 {
            let center = bone.transform_point3(*center);
            let reach = Vec3::splat(radius * stretch(bone));
            low = low.min(center - reach);
            high = high.max(center + reach);
        }
    }
    if low.x > high.x {
        return (Vec3::ZERO, 0.0);
    }
    ((low + high) * 0.5, (high - low).length() * 0.5)
}

pub(crate) fn stretch(matrix: &Affine3A) -> f32 {
    let axes = matrix.matrix3;
    axes.x_axis
        .length_squared()
        .max(axes.y_axis.length_squared())
        .max(axes.z_axis.length_squared())
        .sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_strongest_morphs_are_kept() {
        let [first, second] = strongest(&[0.1, 0.0, -0.9, 0.4, 0.2, 0.3]);
        assert_eq!(first, [2.0, -0.9, 3.0, 0.4]);
        assert_eq!(second, [5.0, 0.3, 4.0, 0.2]);
    }
}
