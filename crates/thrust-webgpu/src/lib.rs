#![cfg(target_family = "wasm")]

mod backend;
mod calls;
mod canvas;
mod context;
mod drawing;
mod extras;
mod flying;
mod formats;
mod groups;
mod looks;
mod pipelines;
mod raw;
mod targets;
mod timer;
mod transfer;

pub use backend::WebGpu;
pub use canvas::WebGpuCanvas;
pub use context::WebGpuContext;
pub use thrust_raster::{
    Actor, Beam, Board, Burst, Decal, Environment, FrameStats, Globe, Haze, Impact, Instance, Lamp,
    LightSource, Material, MaterialFlags, MemoryUse, Motion, OwnAir, Panini, ParticleExtras, ParticleKind,
    ParticleRoom, ParticleShape, Quality, Relief, RendererConfig, Ring, Room, Rough, SceneDesc, SceneMesh,
    SceneRoom, SceneStats, Skin, SkinPart, Space, Studio, View, Visibility,
};
pub use thrust_raster::{DecalId, InstanceId, LampId, MaterialId, MeshId, SceneHost};

pub type Painter = thrust_raster::Painter<WebGpuCanvas>;
pub type Renderer = thrust_raster::Renderer<WebGpu>;
