#![cfg(any(target_os = "macos", target_os = "ios"))]

mod backend;
mod canvas;
mod context;
mod extras;
mod formats;
mod pass;
mod pipelines;
mod recorder;
mod targets;
mod transfer;

pub use backend::Metal;
pub use canvas::MetalCanvas;
pub use context::{MetalConfig, MetalContext};
pub use thrust_raster::{
    Actor, Beam, Board, Burst, Decal, Environment, Eyes, FrameStats, Haze, Impact, Instance, Lamp,
    LightSource, Material, MaterialFlags, MemoryUse, Motion, Overlay, ParticleKind, ParticleRoom,
    ParticleShape, Quality, RendererConfig, Room, SceneDesc, SceneMesh, SceneRoom, SceneStats, Skin,
    SkinPart, Studio, View, Visibility,
};

pub type Painter = thrust_raster::Painter<MetalCanvas>;
pub type Renderer = thrust_raster::Renderer<Metal>;
