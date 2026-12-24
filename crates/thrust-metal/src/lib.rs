#![cfg(any(target_os = "macos", target_os = "ios"))]

mod backend;
mod canvas;
mod context;
mod formats;
mod pass;
mod pipelines;
mod recorder;
mod targets;

pub use backend::Metal;
pub use canvas::MetalCanvas;
pub use context::{MetalConfig, MetalContext};
pub use thrust_raster::{
    Actor, Environment, FrameStats, Instance, LightSource, Material, MaterialFlags, MemoryUse, Motion,
    Quality, RendererConfig, Room, SceneDesc, SceneMesh, SceneRoom, SceneStats, Skin, SkinPart, View,
    Visibility,
};

pub type Painter = thrust_raster::Painter<MetalCanvas>;
pub type Renderer = thrust_raster::Renderer<Metal>;
