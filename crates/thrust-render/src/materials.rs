use crate::scene::{Material, MaterialFlags};
use thrust_asset::{TextureJob, TextureKind};
use thrust_core::bytemuck::{Pod, Zeroable};
use thrust_core::{Error, Result};

const LAYERS: usize = 8;
pub(crate) const NO_TEXTURE: u32 = u32::MAX;
const HAIR: f32 = 2.0;
pub(crate) const SCREEN: u32 = MaterialFlags::SCREEN.0 as u32;
const EYE: f32 = 3.0;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct MaterialRecord {
    pub textures: [u32; 4],
    pub color: [f32; 3],
    pub emissive: f32,
    pub roughness: f32,
    pub metal: f32,
    pub uv_scale: f32,
    pub flags: u32,
    pub verge: f32,
    pub base: u32,
    pub ior: f32,
    pub scatter: f32,
    pub coat: f32,
    pub sheen: f32,
    pub brushed: f32,
    pub finish: u32,
}

impl MaterialRecord {
    pub fn new(material: &Material) -> Self {
        Self {
            textures: [NO_TEXTURE; 4],
            color: material.color,
            emissive: material.emissive,
            roughness: material.roughness,
            metal: material.metal,
            uv_scale: material.uv_scale,
            flags: material.traits().0 as u32,
            verge: material.eye.map_or(material.verge, |eye| eye.iris),
            base: if material.flags.contains(MaterialFlags::WINDOW) {
                (material.rooms.start | material.rooms.len() << 16) as u32
            } else {
                material.base.0 as u32
            },
            ior: material.ior.max(1.0),
            scatter: material.scatter,
            coat: if material.flags.contains(MaterialFlags::SKIN) {
                material.sweat.clamp(0.0, 1.0)
            } else {
                material
                    .eye
                    .map_or(material.coat.clamp(0.0, 1.0), |eye| eye.depth)
            },
            sheen: material
                .eye
                .map_or(material.sheen.clamp(0.0, 1.0), |eye| eye.pupil.clamp(0.05, 0.95)),
            brushed: if material.eye.is_some() {
                EYE
            } else if material.hair {
                HAIR
            } else {
                material.brushed.clamp(-1.0, 1.0)
            },
            finish: (material.flags.0 >> 32) as u32,
        }
    }
}

pub(crate) fn collect_jobs(materials: &[Material]) -> (Vec<TextureJob>, Vec<[Option<usize>; 4]>) {
    let mut jobs: Vec<TextureJob> = Vec::new();
    let mut slots = Vec::with_capacity(materials.len());
    for material in materials {
        let color = if material.cutout {
            TextureKind::ColorCutout
        } else {
            TextureKind::Color
        };
        let sources = [
            (&material.albedo, color),
            (&material.normal, TextureKind::Normal),
            (&material.arm, TextureKind::Data),
            (&material.height, TextureKind::Height),
        ];
        slots.push(sources.map(|(path, kind)| {
            path.as_ref().map(|path| {
                let job = TextureJob {
                    path: path.clone(),
                    kind,
                };
                jobs.iter().position(|known| *known == job).unwrap_or_else(|| {
                    jobs.push(job);
                    jobs.len() - 1
                })
            })
        }));
    }
    (jobs, slots)
}

pub(crate) fn check_layers(materials: &[Material]) -> Result<()> {
    let (_, slots) = collect_jobs(materials);
    materials
        .iter()
        .try_for_each(|material| check_ground(material, &slots))
}

pub(crate) fn check_ground(material: &Material, slots: &[[Option<usize>; 4]]) -> Result<()> {
    if !material.flags.contains(MaterialFlags::LAYERED) {
        return Ok(());
    }
    let layers = slots.get(material.base.0..material.base.0 + LAYERS);
    let painted = layers.is_some_and(|layers| layers.iter().all(|slots| slots[0].is_some()));
    if painted && material.normal.is_some() && material.height.is_some() {
        return Ok(());
    }
    let text = "a layered material needs a normal map, a height map and eight materials with pictures";
    Err(Error::new("render.layers", text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Eye;
    use thrust_scene::MaterialId;

    #[test]
    fn an_eye_brings_its_iris_depth_and_pupil() {
        let eye = Eye {
            iris: 0.06,
            depth: 0.15,
            pupil: 0.3,
        };
        let record = MaterialRecord::new(&Material {
            eye: Some(eye),
            ..Material::default()
        });
        assert_eq!([record.verge, record.coat, record.sheen], [0.06, 0.15, 0.3]);
        assert_eq!(record.brushed, EYE);
    }

    #[test]
    fn layered_ground_without_pictures_is_refused() {
        let layer = Material {
            albedo: Some("grass.png".into()),
            ..Material::default()
        };
        let mut ground = Material {
            flags: MaterialFlags::LAYERED,
            normal: Some("fine.png".into()),
            height: Some("broad.png".into()),
            ..Material::default()
        };
        let mut all = vec![layer; LAYERS];
        assert!(check_layers(&all).is_ok());
        all.push(ground.clone());
        assert!(check_layers(&all).is_ok());
        ground.base = MaterialId(1);
        all[LAYERS] = ground.clone();
        assert!(check_layers(&all).is_err());
        (ground.base, ground.height) = (MaterialId(0), None);
        all[LAYERS] = ground;
        assert!(check_layers(&all).is_err());
    }
}
