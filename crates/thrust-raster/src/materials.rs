use crate::backend::{Backend, BufferKind, BufferUse, Filter, Pixels, TextureLayout};
use crate::quality::Quality;
use std::collections::HashMap;
use std::mem::offset_of;
use thrust_asset::{
    AssetStore, Texture, TextureCoding, TextureJob, TextureKind, load_texture_as, texture_size,
};
use thrust_core::bytemuck::{self, Pod, Zeroable};
use thrust_core::{Error, Result, parallel};
use thrust_scene::{Material, MaterialFlags};

const BATCH: usize = 8;
const LEAST_SIDE: u32 = 64;
const WIDEST_SCATTER: f32 = 0.02;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct SurfaceData {
    tint: [f32; 3],
    emissive: f32,
    roughness: f32,
    metal: f32,
    uv_scale: f32,
    cutoff: f32,
    flags: u32,
    layers: [f32; 3],
    values: [f32; 8],
    scatter: [f32; 4],
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Look {
    pub water: bool,
    pub veil: bool,
    pub glass: bool,
    pub skinned: bool,
    pub cutout: bool,
    pub bumpy: bool,
    pub layered: bool,
    pub shader: u8,
}

impl Look {
    pub const COUNT: usize = 16;
    pub const DEPTH_COUNT: usize = 4;

    pub fn numbered(index: usize) -> Self {
        Self {
            water: false,
            veil: false,
            glass: false,
            cutout: index & 1 != 0,
            skinned: index & 2 != 0,
            bumpy: index & 4 != 0,
            layered: index & 8 != 0,
            shader: 0,
        }
    }

    pub fn index(self) -> usize {
        [self.cutout, self.skinned, self.bumpy, self.layered]
            .iter()
            .rev()
            .fold(0, |sum, flag| sum * 2 + usize::from(*flag))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layer {
    Solid,
    Water,
    Veil,
    Glass,
}

impl Look {
    pub fn layer(self) -> Layer {
        match (self.water, self.veil) {
            (true, _) => Layer::Water,
            (_, true) => Layer::Veil,
            _ if self.glass => Layer::Glass,
            _ => Layer::Solid,
        }
    }
}

#[derive(Clone, Copy)]
struct Entry {
    textures: [Option<usize>; 3],
    look: Look,
    thin: bool,
    hidden: bool,
    values: [f32; 8],
}

pub(crate) struct Materials<B: Backend> {
    entries: Vec<Option<Entry>>,
    known: HashMap<TextureJob, usize>,
    textures: Vec<B::Texture>,
    white: B::Texture,
    flat: B::Texture,
    pub surfaces: B::Buffer,
    pub stride: usize,
    bumpy: bool,
    studio: bool,
    clear: bool,
    pub texture_bytes: usize,
    pub texture_side: u32,
}

fn scattered(material: &Material) -> f32 {
    if material.flags.contains(MaterialFlags::SKIN) {
        (material.scatter.max(0.0) / WIDEST_SCATTER).sqrt().min(1.0)
    } else {
        0.0
    }
}

fn layers(material: &Material) -> [f32; 3] {
    let bare = [
        MaterialFlags::FOLIAGE,
        MaterialFlags::GRASS,
        MaterialFlags::NEEDLES,
        MaterialFlags::WINDOW,
        MaterialFlags::SEA,
        MaterialFlags::GLASS,
        MaterialFlags::SKIN,
    ];
    if bare.into_iter().any(|flag| material.flags.contains(flag)) {
        [0.0; 3]
    } else if material.sheen > 0.0 {
        [0.0, material.sheen.min(1.0), 0.0]
    } else if material.coat > 0.0 {
        [material.coat.min(1.0), 0.0, 0.0]
    } else {
        [0.0, 0.0, material.brushed.clamp(-1.0, 1.0)]
    }
}

pub(crate) fn jobs(material: &Material, bumpy: bool) -> [Option<TextureJob>; 3] {
    let color = if material.cutout {
        TextureKind::ColorCutout
    } else {
        TextureKind::Color
    };
    let normal = material.normal.as_ref().filter(|_| bumpy);
    let job = |path: Option<&String>, kind| {
        path.map(|path| TextureJob {
            path: path.clone(),
            kind,
        })
    };
    [
        job(material.albedo.as_ref(), color),
        job(material.arm.as_ref(), TextureKind::Data),
        job(normal, TextureKind::Normal),
    ]
}

fn largest_side(sources: &[([u32; 2], TextureKind)], coding: TextureCoding, side: u32, budget: usize) -> u32 {
    let mut limit = side;
    while limit > LEAST_SIDE {
        let bytes = sources.iter().map(|(size, kind)| {
            let shift = (0..16).find(|shift| (size[0] >> shift).max(size[1] >> shift) <= limit);
            let size = size.map(|side| (side >> shift.unwrap_or(0)).max(4));
            coding.mip_bytes(*kind, size) * 4 / 3
        });
        if bytes.sum::<usize>() <= budget {
            break;
        }
        limit /= 2;
    }
    limit
}

fn wanted(materials: &[Material], bumpy: bool) -> (HashMap<TextureJob, usize>, Vec<TextureJob>) {
    let mut known = HashMap::new();
    let mut wanted = Vec::new();
    for job in materials
        .iter()
        .flat_map(|material| jobs(material, bumpy))
        .flatten()
    {
        known.entry(job).or_insert_with_key(|job: &TextureJob| {
            wanted.push(job.clone());
            wanted.len() - 1
        });
    }
    (known, wanted)
}

pub fn texture_jobs(materials: &[Material], quality: &Quality) -> Vec<TextureJob> {
    wanted(materials, quality.normal_maps).1
}

fn fitting_side(
    jobs: &[TextureJob],
    store: &AssetStore,
    coding: TextureCoding,
    quality: &Quality,
) -> Result<u32> {
    let glances = parallel::map(jobs, |job| {
        texture_size(job, store, coding).map(|size| (size, job.kind))
    })?;
    let budget = (quality.texture_megabytes as usize) << 20;
    Ok(largest_side(&glances, coding, quality.texture_side, budget))
}

fn upload<B: Backend>(
    device: &B,
    kind: TextureKind,
    texture: &Texture,
    quality: &Quality,
) -> Result<B::Texture> {
    device.texture(TextureLayout {
        levels: texture.mips,
        anisotropy: quality.anisotropy,
        ..TextureLayout::plain(
            Pixels::Material(device.limits().coding, kind),
            texture.size,
            Filter::Repeating,
            Some(&texture.data),
        )
    })
}

impl<B: Backend> Materials<B> {
    pub fn refresh(
        &mut self,
        device: &B,
        store: &AssetStore,
        quality: &Quality,
        index: usize,
    ) -> Result<bool> {
        let coding = device.limits().coding;
        if index == 0 {
            let jobs: Vec<_> = self.known.keys().cloned().collect();
            self.texture_side = fitting_side(&jobs, store, coding, quality)?;
        }
        let Some((job, _)) = self.known.iter().find(|(_, place)| **place == index) else {
            return Ok(false);
        };
        let loaded = load_texture_as(job, store, self.texture_side, coding)?;
        let fresh = upload(device, job.kind, &loaded, quality)?;
        let old = std::mem::replace(&mut self.textures[index], fresh);
        self.texture_bytes += B::texture_bytes(&self.textures[index]);
        self.texture_bytes -= B::texture_bytes(&old);
        device.delete_texture(old);
        Ok(index + 1 < self.textures.len())
    }

    pub fn new(
        device: &B,
        materials: &[Material],
        room: usize,
        store: &AssetStore,
        quality: &Quality,
    ) -> Result<Self> {
        let coding = device.limits().coding;
        let (known, wanted) = wanted(materials, quality.normal_maps);
        let side = fitting_side(&wanted, store, coding, quality)?;
        let mut textures = Vec::with_capacity(wanted.len());
        for batch in wanted.chunks(BATCH) {
            let loaded = parallel::map(batch, |job| load_texture_as(job, store, side, coding))?;
            for (job, texture) in batch.iter().zip(loaded) {
                textures.push(upload(device, job.kind, &texture, quality)?);
            }
        }
        let single = |color: [u8; 4]| {
            let layout = TextureLayout::plain(Pixels::Rgba8, [1, 1], Filter::Smooth, Some(&color));
            device.texture(layout)
        };
        let stride = size_of::<SurfaceData>().next_multiple_of(device.limits().uniform_alignment);
        let count = materials.len() + room;
        let mut output = Self {
            entries: vec![None; count],
            known,
            texture_bytes: textures.iter().map(B::texture_bytes).sum(),
            textures,
            white: single([255; 4])?,
            flat: single([128, 128, 255, 255])?,
            surfaces: device.buffer(BufferKind::Uniforms, count * stride, BufferUse::Patched)?,
            stride,
            bumpy: quality.normal_maps,
            studio: quality.studio,
            clear: device.limits().effects && !quality.studio,
            texture_side: side,
        };
        for (index, material) in materials.iter().enumerate() {
            output.set(device, index, material)?;
        }
        Ok(output)
    }

    pub fn set(&mut self, device: &B, index: usize, material: &Material) -> Result<()> {
        let mut textures = [None; 3];
        for (slot, job) in textures.iter_mut().zip(jobs(material, self.bumpy)) {
            if let Some(job) = job {
                let place = self.known.get(&job).ok_or_else(|| {
                    let text = format!("the loaded scene does not know the texture {}", job.path);
                    Error::new("raster.scene", text)
                })?;
                *slot = Some(*place);
            }
        }
        let glass = self.clear && material.flags.contains(MaterialFlags::GLASS);
        let before = self.entries[index];
        let values = before.map_or([0.0; 8], |entry| entry.values);
        let data = SurfaceData {
            values,
            tint: material.color,
            emissive: material.emissive,
            roughness: material.roughness,
            metal: material.metal,
            uv_scale: material.uv_scale,
            cutoff: 0.5,
            flags: material.flags.0 as u32,
            layers: if glass {
                [material.ior.max(1.0), 0.0, 0.0]
            } else {
                layers(material)
            },
            scatter: [scattered(material), 0.0, 0.0, 0.0],
        };
        device.write_buffer(&self.surfaces, index * self.stride, bytemuck::bytes_of(&data))?;
        let has = |flag| self.studio && material.flags.contains(flag);
        self.entries[index] = Some(Entry {
            textures,
            look: Look {
                water: material.flags.contains(MaterialFlags::SEA),
                veil: has(MaterialFlags::VEIL) || has(MaterialFlags::PORTAL),
                skinned: false,
                cutout: material.cutout && textures[0].is_some()
                    || material.flags.contains(MaterialFlags::SHELL),
                bumpy: textures[2].is_some(),
                glass,
                layered: !glass && data.layers != [0.0; 3],
                shader: before.map_or(0, |entry| entry.look.shader),
            },
            thin: material.flags.contains(MaterialFlags::GRASS),
            hidden: material.flags.contains(MaterialFlags::DRIP),
            values,
        });
        Ok(())
    }

    pub fn dress(&mut self, device: &B, index: usize, shader: u8, values: [f32; 8]) -> Result<()> {
        if let Some(entry) = &mut self.entries[index] {
            entry.look.shader = shader;
            entry.values = values;
        }
        let offset = index * self.stride + offset_of!(SurfaceData, values);
        device.write_buffer(&self.surfaces, offset, bytemuck::bytes_of(&values))
    }

    pub fn clear(&mut self, index: usize) {
        self.entries[index] = None;
    }

    pub fn look(&self, index: usize, skinned: bool) -> Option<Look> {
        let entry = self.entries.get(index).copied().flatten()?;
        (!entry.hidden).then_some(Look {
            skinned,
            ..entry.look
        })
    }

    pub fn is_thin(&self, index: usize) -> bool {
        self.entries[index].is_some_and(|entry| entry.thin)
    }

    pub fn exists(&self, index: usize) -> bool {
        self.entries.get(index).is_some_and(Option::is_some)
    }

    pub fn textures(&self, index: usize) -> [&B::Texture; 3] {
        let chosen = self.entries[index].map_or([None; 3], |entry| entry.textures);
        let texture = |slot: usize, missing| chosen[slot].map_or(missing, |slot| &self.textures[slot]);
        [
            texture(0, &self.white),
            texture(1, &self.white),
            texture(2, &self.flat),
        ]
    }

    pub fn texture_count(&self) -> usize {
        self.textures.len()
    }

    pub fn buffer_bytes(&self) -> usize {
        B::buffer_bytes(&self.surfaces)
    }

    pub fn delete(self, device: &B) {
        for texture in self.textures {
            device.delete_texture(texture);
        }
        device.delete_texture(self.white);
        device.delete_texture(self.flat);
        device.delete_buffer(self.surfaces);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_keep_their_numbers() {
        for index in 0..Look::COUNT {
            assert_eq!(Look::numbered(index).index(), index);
        }
    }

    #[test]
    fn a_material_has_one_layer_and_leaves_have_none() {
        let mut material = Material {
            coat: 2.0,
            sheen: 0.5,
            brushed: -3.0,
            ..Material::default()
        };
        assert_eq!(layers(&material), [0.0, 0.5, 0.0]);
        material.sheen = 0.0;
        assert_eq!(layers(&material), [1.0, 0.0, 0.0]);
        material.coat = 0.0;
        assert_eq!(layers(&material), [0.0, 0.0, -1.0]);
        material.flags = MaterialFlags::FOLIAGE;
        assert_eq!(layers(&material), [0.0; 3]);
    }

    #[test]
    fn the_budget_halves_the_side_until_textures_fit() {
        let sources = [([1024, 1024], TextureKind::Color); 4];
        let side = |megabytes: usize| largest_side(&sources, TextureCoding::Bc, 2048, megabytes << 20);
        assert_eq!(side(8), 2048);
        assert_eq!(side(1), 512);
        assert_eq!(side(0), LEAST_SIDE);
    }
}
