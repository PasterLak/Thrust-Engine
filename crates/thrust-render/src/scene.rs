use std::ops::{BitOr, Range};
use thrust_asset::Mesh;
use thrust_core::math::Affine3A;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct MaterialFlags(pub(crate) u32);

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
    pub const PAINTED: Self = Self(524_288);
    pub const LAYERED: Self = Self(1_048_576);
    pub const RUSTED: Self = Self(2_097_152);
    pub const SHEER: Self = Self(4_194_304);
    pub const GILDED: Self = Self(8_388_608);

    pub const GLOW: Self = Self(1 << 24);
    pub const INK: Self = Self(1 << 25);
    pub const PIT: Self = Self(1 << 26);
    pub const PORTAL: Self = Self(1 << 27);
    pub const SHELL: Self = Self(1 << 28);
    pub const VEIL: Self = Self(1 << 29);

    pub const TEXTURED: Self = Self(1 << 30);
    pub const ALL: Self = Self(u32::MAX);

    const SPECIAL: u32 = Self::WINDOW.0 | Self::TERRAIN.0 | Self::SEA.0 | Self::PAINTED.0 | Self::LAYERED.0;

    pub(crate) fn needs(desc: &SceneDesc) -> Self {
        let flags = desc.materials.iter().map(|material| material.flags);
        let parts = desc.meshes.iter().flat_map(|mesh| &mesh.parts);
        let drawn = parts.map(
            |(material, _)| match desc.materials[*material].flags.0 & Self::SPECIAL {
                0 => Self::TEXTURED,
                _ => Self::NONE,
            },
        );
        flags.chain(drawn).fold(Self::NONE, Self::bitor)
    }

    pub(crate) fn sieved(self) -> bool {
        self.0 & (Self::PORTAL.0 | Self::SHELL.0 | Self::VEIL.0) != 0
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
    pub base: usize,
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
            base: 0,
            rooms: 0..0,
        }
    }
}

#[derive(Default)]
pub struct SceneMesh {
    pub parts: Vec<(usize, Mesh)>,
    pub flexible: bool,
    pub reach: f32,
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
    Blanket {
        depth: f32,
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
    pub(crate) fn record(self) -> (u32, [f32; 4]) {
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
            Self::Shed { strength } => (1, [strength, 0.0, 0.0, 1.0]),
            Self::Blanket { depth } => (7, [depth, 0.0, 0.0, 0.0]),
            Self::Float { roll } => (2, [roll, 0.0, 0.0, 0.0]),
            Self::Detail {
                size,
                range,
                finest,
                coarsest,
            } => (4, [size, range, f32::from(finest), f32::from(coarsest)]),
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
}

#[derive(Clone, Copy)]
pub struct Instance {
    pub mesh: usize,
    pub transform: Affine3A,
    pub visibility: Visibility,
    pub motion: Motion,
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

#[derive(Default)]
pub struct SceneDesc {
    pub materials: Vec<Material>,
    pub meshes: Vec<SceneMesh>,
    pub instances: Vec<Instance>,
    pub lights: Vec<LightSource>,
    pub rooms: Vec<Room>,
    pub room_light: Vec<u32>,
    pub tints: Vec<[u8; 4]>,
    pub crowd: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct SceneStats {
    pub unique_triangles: usize,
    pub instanced_triangles: usize,
    pub instances: usize,
    pub textures: usize,
}
