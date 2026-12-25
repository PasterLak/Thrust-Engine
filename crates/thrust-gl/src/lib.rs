mod backend;
mod canvas;
mod device;
mod extras;
mod finish;
mod programs;
mod targets;
mod texture;

pub use backend::OpenGl;
pub use canvas::GlCanvas;
pub use thrust_raster::{
    Actor, Beam, Board, Burst, Decal, Environment, Eyes, FrameStats, Globe, Haze, Impact, Instance, Lamp,
    LightSource, Material, MaterialFlags, MemoryUse, Motion, Overlay, ParticleKind, ParticleRoom,
    ParticleShape, Quality, RendererConfig, Ring, Room, SceneDesc, SceneMesh, SceneRoom, SceneStats, Skin,
    SkinPart, Space, Studio, View, Visibility,
};

pub type Painter = thrust_raster::Painter<GlCanvas>;
pub type Renderer = thrust_raster::Renderer<OpenGl>;
