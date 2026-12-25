use crate::scene::{Material, MaterialFlags};
use thrust_core::bytemuck::{Pod, Zeroable};

pub(crate) const NO_TEXTURE: u32 = u32::MAX;
const LAYERED: u32 = 1 << 21;
const HAIR: f32 = 2.0;
pub(crate) const SCREEN: u32 = 1 << 22;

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
            flags: material.flags.0
                | if material.coat > 0.0 || material.sheen > 0.0 || material.brushed != 0.0 || material.hair {
                    LAYERED
                } else {
                    0
                },
            verge: material.verge,
            base: if material.flags.contains(MaterialFlags::WINDOW) {
                (material.rooms.start | material.rooms.len() << 16) as u32
            } else {
                material.base as u32
            },
            ior: material.ior.max(1.0),
            scatter: material.scatter,
            coat: material.coat.clamp(0.0, 1.0),
            sheen: material.sheen.clamp(0.0, 1.0),
            brushed: if material.hair {
                HAIR
            } else {
                material.brushed.clamp(-1.0, 1.0)
            },
        }
    }
}
