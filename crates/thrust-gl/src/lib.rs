mod backend;
mod canvas;
mod device;
mod programs;
mod targets;
mod texture;

pub use backend::OpenGl;
pub use canvas::GlCanvas;
pub use thrust_raster::{
    Actor, Beam, Environment, Eyes, FrameStats, Haze, Instance, LightSource, Material, MaterialFlags,
    MemoryUse, Motion, Overlay, Quality, RendererConfig, Room, SceneDesc, SceneMesh, SceneRoom, SceneStats,
    Skin, SkinPart, Studio, View, Visibility,
};

pub type Painter = thrust_raster::Painter<GlCanvas>;
pub type Renderer = thrust_raster::Renderer<OpenGl>;
