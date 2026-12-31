use crate::baked::BakedLight;
use crate::decals::Decal;
use crate::ids::{MaterialId, MeshId};
use crate::lamps::Lamp;
use crate::particles::{ParticleExtras, ParticleRoom};
use std::ops::{BitOr, Range};
use std::sync::Arc;
use thrust_asset::{Influence, LightProfile, Mesh, MorphDelta, RigPart, Skeleton};
use thrust_core::math::Affine3A;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct MaterialFlags(pub u64);

impl MaterialFlags {
    pub const NONE: Self = Self(0);
    pub const FOLIAGE: Self = Self(1);
    pub const WET: Self = Self(2);
    pub const WINDOW: Self = Self(4);
    pub const LAMP: Self = Self(8);
    pub const GRASS: Self = Self(16);
    pub const TINTED: Self = Self(32);
    pub const RELIEF: Self = Self(64);
    pub const WEATHERED: Self = Self(128);
    pub const TERRAIN: Self = Self(256);
    pub const SEA: Self = Self(512);
    pub const DRIP: Self = Self(1024);
    pub const NEEDLES: Self = Self(2048);
    pub const PAINT: Self = Self(4096);
    pub const MOSS: Self = Self(8192);
    pub const BLENDED: Self = Self(16384);
    pub const CLOTH: Self = Self(32768);
    pub const TARMAC: Self = Self(65536);
    pub const WAX: Self = Self(131_072);
    pub const BIRCH: Self = Self(262_144);
    pub const SKIN: Self = Self(1 << 19);
    pub const LIGHT: Self = Self(1 << 20);
    pub const COATED: Self = Self(1 << 21);
    pub const SCREEN: Self = Self(1 << 22);
    pub const PACKED: Self = Self(1 << 23);
    pub const GLASS: Self = Self(1 << 30);
    pub const GLOW: Self = Self(1 << 24);
    pub const INK: Self = Self(1 << 25);
    pub const PIT: Self = Self(1 << 26);
    pub const PORTAL: Self = Self(1 << 27);
    pub const SHELL: Self = Self(1 << 28);
    pub const VEIL: Self = Self(1 << 29);
    pub const TURNS: Self = Self(1 << 31);
    pub const PAINTED: Self = Self(1 << 32);
    pub const LAYERED: Self = Self(1 << 33);
    pub const RUSTED: Self = Self(1 << 34);
    pub const SHEER: Self = Self(1 << 35);
    pub const GILDED: Self = Self(1 << 36);
    pub const LIT: Self = Self(1 << 37);

    pub const LACQUER: Self = Self(1 << 40);
    pub const TILES: Self = Self(1 << 41);
    pub const PUDDLES: Self = Self(1 << 42);
    pub const VARNISH: Self = Self(1 << 43);
    pub const FABRIC: Self = Self(1 << 44);
    pub const THIN: Self = Self(1 << 45);
    pub const FILM: Self = Self(1 << 46);
    pub const FLAME: Self = Self(1 << 47);
    pub const PANE: Self = Self(1 << 48);
    pub const PAGED: Self = Self(1 << 61);
    pub const AGED: Self = Self(1 << 49);
    pub const WEB: Self = Self(1 << 50);
    pub const SOIL: Self = Self(1 << 62);
    pub const TEXTURED: Self = Self(1 << 63);
    pub const ALL: Self = Self(u64::MAX);

    pub const INDOOR: Self = Self(
        Self::RELIEF.0
            | Self::LIGHT.0
            | Self::COATED.0
            | Self::SCREEN.0
            | Self::GLOW.0
            | Self::TEXTURED.0
            | Self::LACQUER.0
            | Self::TILES.0
            | Self::PUDDLES.0
            | Self::VARNISH.0
            | Self::FABRIC.0
            | Self::THIN.0
            | Self::FILM.0
            | Self::FLAME.0
            | Self::PANE.0
            | Self::AGED.0
            | Self::WEB.0,
    );

    const SPECIAL: u64 = Self::WINDOW.0 | Self::TERRAIN.0 | Self::SEA.0 | Self::PAINTED.0 | Self::LAYERED.0;

    pub fn needs(desc: &SceneDesc) -> Self {
        let later = match desc.later_flags {
            _ if desc.room.materials == 0 => Self::NONE,
            Some(flags) => flags,
            None => return Self::ALL,
        };
        let flags = desc.materials.iter().map(Material::traits);
        let parts = desc.meshes.iter().flat_map(|mesh| &mesh.parts);
        let drawn = parts.map(|(material, _)| desc.materials[material.0].needs());
        let ground = if desc.ground_patches > 0 {
            Self::SOIL
        } else {
            Self::NONE
        };
        let paged = if desc.page_megabytes > 0 {
            Self::PAGED
        } else {
            Self::NONE
        };
        flags
            .chain(drawn)
            .fold(ground.with(paged).with(later), Self::bitor)
    }

    pub fn sieved(self) -> bool {
        self.0 & (Self::PORTAL.0 | Self::SHELL.0 | Self::VEIL.0 | Self::FLAME.0 | Self::PANE.0) != 0
    }

    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

impl BitOr for MaterialFlags {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eye {
    pub iris: f32,
    pub depth: f32,
    pub pupil: f32,
}

#[derive(Clone, Debug)]
pub struct Material {
    pub albedo: Option<String>,
    pub normal: Option<String>,
    pub arm: Option<String>,
    pub height: Option<String>,
    pub cutout: bool,
    pub color: [f32; 3],
    pub emissive: f32,
    pub roughness: f32,
    pub metal: f32,
    pub uv_scale: f32,
    pub flags: MaterialFlags,
    pub verge: f32,
    pub base: MaterialId,
    pub ior: f32,
    pub scatter: f32,
    pub coat: f32,
    pub sweat: f32,
    pub sheen: f32,
    pub brushed: f32,
    pub hair: bool,
    pub eye: Option<Eye>,
    pub rooms: Range<usize>,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            albedo: None,
            normal: None,
            arm: None,
            height: None,
            cutout: false,
            color: [1.0; 3],
            emissive: 0.0,
            roughness: 1.0,
            metal: 0.0,
            uv_scale: 1.0,
            flags: MaterialFlags::NONE,
            verge: 0.0,
            base: MaterialId(0),
            ior: 1.5,
            scatter: 0.0014,
            coat: 0.0,
            sweat: 0.0,
            sheen: 0.0,
            brushed: 0.0,
            hair: false,
            eye: None,
            rooms: 0..0,
        }
    }
}

impl Material {
    pub fn opaque(&self) -> bool {
        !self.cutout && !self.flags.sieved() && !self.flags.contains(MaterialFlags::DRIP)
    }

    pub fn needs(&self) -> MaterialFlags {
        match self.flags.0 & MaterialFlags::SPECIAL {
            0 => self.traits() | MaterialFlags::TEXTURED,
            _ => self.traits(),
        }
    }

    pub fn traits(&self) -> MaterialFlags {
        if self.coat > 0.0 || self.sheen > 0.0 || self.brushed != 0.0 || self.hair || self.eye.is_some() {
            self.flags | MaterialFlags::COATED
        } else {
            self.flags
        }
    }
}

#[derive(Default)]
pub struct SceneMesh {
    pub parts: Vec<(MaterialId, Mesh)>,
    pub flexible: bool,
}

impl SceneMesh {
    pub fn new(material: MaterialId, mesh: Mesh) -> Self {
        Self {
            parts: vec![(material, mesh)],
            flexible: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    Still,
    Sway {
        strength: f32,
    },
    Grass {
        strength: f32,
    },
    Wilt {
        strength: f32,
        loss: f32,
    },
    Shed {
        strength: f32,
    },
    Bloom {
        strength: f32,
    },
    Blanket {
        depth: f32,
    },
    Litter {
        share: f32,
    },
    Float {
        roll: f32,
    },
    Detail {
        size: f32,
        range: f32,
        finest: bool,
        coarsest: bool,
    },
    Grove {
        size: f32,
        range: f32,
        finest: bool,
        coarsest: bool,
        leaves: bool,
    },
    Circle {
        radius: f32,
        speed: f32,
        phase: f32,
        wing: f32,
    },
    Guided,
    Drift {
        phase: f32,
        life: f32,
        turn: f32,
        wander: f32,
    },
}

impl Motion {
    pub fn record(self) -> (u32, [f32; 4]) {
        match self {
            Self::Still => (0, [0.0; 4]),
            Self::Guided => (5, [0.0; 4]),
            Self::Drift {
                phase,
                life,
                turn,
                wander,
            } => (6, [phase, life, turn, wander]),
            Self::Sway { strength } => (1, [strength, 0.0, 0.0, 0.0]),
            Self::Grass { strength } => (1, [strength, 1.0, 0.88, 0.0]),
            Self::Wilt { strength, loss } => (1, [strength, 0.0, loss, 0.0]),
            Self::Bloom { strength } => (1, [strength, 0.0, 1.0, -1.0]),
            Self::Shed { strength } => (1, [strength, 0.0, 0.0, 1.0]),
            Self::Blanket { depth } => (7, [depth, 0.0, 0.0, 0.0]),
            Self::Litter { share } => (8, [share, 0.0, 0.0, 0.0]),
            Self::Float { roll } => (2, [roll, 0.0, 0.0, 0.0]),
            Self::Detail {
                size,
                range,
                finest,
                coarsest,
            } => (4, [size, range, f32::from(finest), f32::from(coarsest)]),
            Self::Grove {
                size,
                range,
                finest,
                coarsest,
                leaves,
            } => {
                let level = f32::from(finest) + 2.0 * f32::from(coarsest);
                (11, [size, range, level, f32::from(leaves)])
            }
            Self::Circle {
                radius,
                speed,
                phase,
                wing,
            } => (3, [radius, speed, phase, wing]),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Visibility {
    Solid,
    Shadowless,
    RainOnly,
    Interior,
    Veil,
    Glass,
}

impl Visibility {
    pub fn mask(self) -> u32 {
        match self {
            Self::Solid => 1,
            Self::Shadowless => 2,
            Self::RainOnly => 4,
            Self::Interior => 8,
            Self::Veil => 16,
            Self::Glass => 2 | 32,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Instance {
    pub mesh: MeshId,
    pub transform: Affine3A,
    pub visibility: Visibility,
    pub motion: Motion,
}

impl Instance {
    pub fn new(mesh: MeshId, transform: Affine3A) -> Self {
        Self {
            mesh,
            transform,
            visibility: Visibility::Solid,
            motion: Motion::Still,
        }
    }
}

#[derive(Clone, Copy)]
pub struct LightSource {
    pub position: [f32; 3],
    pub radius: f32,
    pub color: [f32; 3],
}

#[derive(Clone, Copy)]
pub struct Room {
    pub origin: [f32; 3],
    pub sill: f32,
    pub lamp: [f32; 3],
    pub glow: f32,
    pub size: [f32; 3],
    pub spacing: f32,
    pub window: [f32; 2],
}

#[derive(Clone, Default)]
pub struct SkinPart {
    pub influences: Vec<Influence>,
    pub first_morph: usize,
    pub morphs: Vec<Vec<MorphDelta>>,
}

#[derive(Clone, Default)]
pub struct Skin {
    pub mesh: MeshId,
    pub bones: usize,
    pub morphs: usize,
    pub parts: Vec<SkinPart>,
}

impl Skin {
    pub fn new(mesh: MeshId, skeleton: &Skeleton, parts: &[RigPart]) -> Self {
        let part = |part: &RigPart| SkinPart {
            influences: part.influences.clone(),
            first_morph: part.first_morph,
            morphs: part.morphs.clone(),
        };
        Self {
            mesh,
            bones: skeleton.binds.len(),
            morphs: skeleton.morphs.len(),
            parts: parts.iter().map(part).collect(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct GuiseRoom {
    pub mesh: MeshId,
    pub count: usize,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SceneRoom {
    pub instances: usize,
    pub meshes: usize,
    pub parts: usize,
    pub materials: usize,
    pub lamps: usize,
    pub decals: usize,
    pub megabytes: u32,
    pub upload_megabytes: u32,
}

impl SceneRoom {
    pub fn is_empty(&self) -> bool {
        self.instances == 0 && self.meshes == 0 && self.materials == 0
    }
}

#[derive(Default)]
pub struct SceneDesc {
    pub materials: Vec<Material>,
    pub meshes: Vec<SceneMesh>,
    pub instances: Vec<Instance>,
    pub lights: Vec<LightSource>,
    pub lamps: Vec<Lamp>,
    pub profiles: Vec<LightProfile>,
    pub decals: Vec<Decal>,
    pub snow: Option<MaterialId>,
    pub rooms: Vec<Room>,
    pub room_light: Vec<u32>,
    pub reaches: Vec<f32>,
    pub tints: Vec<[u8; 4]>,
    pub crowd: usize,
    pub fine_textures: bool,
    pub skins: Vec<Skin>,
    pub guises: Vec<GuiseRoom>,
    pub ground_patches: usize,
    pub page_megabytes: u32,
    pub room: SceneRoom,
    pub later_flags: Option<MaterialFlags>,
    pub particles: ParticleRoom,
    pub particle_extras: ParticleExtras,
    pub baked: Option<Arc<BakedLight>>,
}

#[derive(Clone, Copy, Debug)]
pub struct SceneStats {
    pub unique_triangles: usize,
    pub instanced_triangles: usize,
    pub instances: usize,
    pub textures: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn room_for_materials_needs_what_later_ones_may_use() {
        let mut desc = SceneDesc {
            materials: vec![Material {
                flags: MaterialFlags::WET,
                ..Material::default()
            }],
            later_flags: Some(MaterialFlags::GLASS),
            ..SceneDesc::default()
        };
        assert_eq!(MaterialFlags::needs(&desc), MaterialFlags::WET);
        desc.room.materials = 1;
        let both = MaterialFlags::WET | MaterialFlags::GLASS;
        assert_eq!(MaterialFlags::needs(&desc), both);
        desc.later_flags = None;
        assert_eq!(MaterialFlags::needs(&desc), MaterialFlags::ALL);
    }
}
