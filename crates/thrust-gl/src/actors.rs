use crate::device::{Device, Unit};
use crate::texture::{Filter, Pixels, Texture, TextureLayout};
use std::collections::HashMap;
use std::ops::Range;
use thrust_asset::{Influence, MorphDelta};
use thrust_core::math::{Affine3A, Vec3};
use thrust_core::{Error, Result, bytemuck};
use thrust_scene::{SceneDesc, Skin};

const COPIES: usize = 3;
const WIDTH: usize = 1024;
const MORPH_TEXELS: usize = 2;
const MORPHS: usize = 4;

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
}

struct SkinBounds {
    mesh: usize,
    bones: Vec<(Vec3, f32)>,
}

pub(crate) struct Actors {
    members: Vec<Member>,
    bounds: Vec<SkinBounds>,
    bones: Vec<Affine3A>,
    morphs: Vec<f32>,
    texels: Vec<[f32; 4]>,
    maps: Vec<Texture>,
    deltas: Texture,
    copy: usize,
    stale: usize,
}

impl Rest {
    pub fn new(desc: &SceneDesc) -> Result<Self> {
        let mut output = Self::default();
        for skin in &desc.skins {
            let broken = || Error::new("gl.scene", format!("the skin of mesh {} does not fit", skin.mesh));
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

fn map(device: &Device, texels: usize, data: Option<&[u8]>) -> Result<Texture> {
    let size = [WIDTH as u32, rows(texels) as u32];
    if size[1] > device.can.largest_texture {
        return Err(Error::new("gl.limit", "too many bones or morph targets"));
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

impl Actors {
    pub fn new(device: &Device, desc: &SceneDesc, rest: &Rest) -> Result<Self> {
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
            stale: COPIES,
        };
        let mut texel = 0;
        for (index, instance) in desc.instances.iter().enumerate() {
            let Some(skin) = desc.skins.iter().position(|skin| skin.mesh == instance.mesh) else {
                continue;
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
            });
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

    pub fn actor(&mut self, instance: usize) -> Option<Actor<'_>> {
        let member = self.member(instance)?;
        let (bones, morphs) = (member.bones.clone(), member.morphs.clone());
        self.stale = COPIES;
        Some(Actor {
            bones: &mut self.bones[bones],
            morphs: &mut self.morphs[morphs],
        })
    }

    pub fn flush(&mut self, device: &Device, mut moved: impl FnMut(usize, Vec3, f32)) -> Result<()> {
        if self.members.is_empty() || self.stale == 0 {
            return Ok(());
        }
        if self.stale == COPIES {
            for member in &self.members {
                let bones = &self.bones[member.bones.clone()];
                let texels = &mut self.texels[member.texel..][..bones.len() * 3 + MORPH_TEXELS];
                for (bone, rows) in bones.iter().zip(texels.chunks_mut(3)) {
                    rows.copy_from_slice(&matrix_rows(bone));
                }
                let strongest = strongest(&self.morphs[member.morphs.clone()]);
                texels[bones.len() * 3..].copy_from_slice(&strongest);
                let (center, radius) = around(bones, &self.bounds[member.skin].bones);
                moved(member.instance, center, radius);
            }
        }
        self.stale -= 1;
        self.copy = (self.copy + 1) % COPIES;
        let place = [0, 0, WIDTH, self.texels.len() / WIDTH];
        device.write_texture(
            &self.maps[self.copy],
            0,
            place,
            bytemuck::cast_slice(&self.texels),
        )
    }

    pub fn bind(&self, device: &Device) {
        if !self.members.is_empty() {
            device.bind_texture(Unit::Bones, &self.maps[self.copy]);
            device.bind_texture(Unit::Morphs, &self.deltas);
        }
    }

    pub fn bytes(&self) -> usize {
        self.maps.iter().map(|map| map.bytes).sum::<usize>() + self.deltas.bytes
    }

    pub fn delete(self, device: &Device) {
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
