#![cfg(target_os = "macos")]

mod backend;
mod context;
mod formats;
mod pass;
mod pipelines;
mod recorder;
mod targets;

pub use backend::Metal;
pub use context::{MetalConfig, MetalContext};
pub use thrust_raster::{
    Actor, Environment, FrameStats, Instance, LightSource, Material, MaterialFlags, MemoryUse, Motion,
    Quality, RendererConfig, Room, SceneDesc, SceneMesh, SceneRoom, SceneStats, Skin, SkinPart, View,
    Visibility,
};

pub type Renderer = thrust_raster::Renderer<Metal>;
