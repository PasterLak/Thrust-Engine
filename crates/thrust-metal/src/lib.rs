#![cfg(any(target_os = "macos", target_os = "ios"))]

mod backend;
mod canvas;
mod context;
mod extras;
mod formats;
mod looks;
mod pass;
mod pipelines;
mod recorder;
mod soil;
mod source;
mod targets;
mod transfer;

pub use backend::Metal;
pub use canvas::MetalCanvas;
pub use context::{MetalConfig, MetalContext};
pub use thrust_raster::{
    Actor, Beam, Board, Burst, Decal, Environment, Eyes, FrameStats, Globe, Ground, GroundLook, Haze, Impact,
    Instance, Lamp, LightSource, Material, MaterialFlags, MemoryUse, Motion, Overlay, OwnAir, Panini,
    ParticleExtras, ParticleKind, ParticleRoom, ParticleShape, Quality, Relief, RendererConfig, Ring, Room,
    Rough, SceneDesc, SceneMesh, SceneRoom, SceneStats, Skin, SkinPart, Space, Studio, View, Visibility,
};
pub use thrust_raster::{DecalId, InstanceId, LampId, MaterialId, MeshId, SceneHost};

pub type Painter = thrust_raster::Painter<MetalCanvas>;
pub type Renderer = thrust_raster::Renderer<Metal>;
