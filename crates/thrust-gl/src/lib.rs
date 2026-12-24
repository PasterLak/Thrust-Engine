mod backend;
mod canvas;
mod device;
mod programs;
mod targets;
mod texture;

pub use backend::OpenGl;
pub use canvas::GlCanvas;
pub use thrust_raster::{
    Actor, Environment, FrameStats, Instance, LightSource, Material, MaterialFlags, MemoryUse, Motion,
    Quality, RendererConfig, Room, SceneDesc, SceneMesh, SceneRoom, SceneStats, Skin, SkinPart, View,
    Visibility,
};

pub type Painter = thrust_raster::Painter<GlCanvas>;
pub type Renderer = thrust_raster::Renderer<OpenGl>;
