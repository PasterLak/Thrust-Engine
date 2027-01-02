mod backend;
mod canvas;
mod device;
mod extras;
mod finish;
mod looks;
mod programs;
mod targets;
mod texture;

pub use backend::OpenGl;
pub use canvas::GlCanvas;
pub use thrust_raster::{
    Actor, Beam, Board, Burst, Decal, Effects, Environment, Eyes, Film, FrameStats, Globe, Ground,
    GroundLook, GuiseRoom, Haze, Impact, Instance, Lamp, LightSource, Material, MaterialFlags, MemoryUse,
    Motion, Overlay, OwnAir, Panini, ParticleExtras, ParticleKind, ParticleRoom, ParticleShape, Quality,
    Relief, RendererConfig, Ring, Room, Rough, SceneDesc, SceneMesh, SceneRoom, SceneStats, Skin, SkinPart,
    Space, SplatPlace, Studio, SurfaceShader, View, Visibility, cook_textures,
};
#[cfg(not(target_family = "wasm"))]
pub use thrust_raster::{BakeDesc, Detail, DetailDesc, DetailHost, DetailStats, DetailView, bake};
pub use thrust_raster::{BakedLight, BakedMood};
pub use thrust_raster::{DecalId, InstanceId, LampId, MaterialId, MeshId, SceneHost};

pub type Painter = thrust_raster::Painter<GlCanvas>;
pub type Crowd<'a> = thrust_raster::Crowd<'a, OpenGl>;
pub type Renderer = thrust_raster::Renderer<OpenGl>;
