mod baked;
#[cfg(not(target_family = "wasm"))]
mod baking;
mod board_pen;
mod boards;
mod canvas;
mod decals;
#[cfg(not(target_family = "wasm"))]
mod detail;
mod globe_table;
mod glows;
mod ground;
mod host;
mod ids;
mod interior;
mod lamps;
#[cfg(test)]
mod open_tests;
mod own_air;
mod panini;
mod particles;
mod planting;
mod roads;
mod scene;
mod shader;
mod space;
mod studio;
mod sun;
mod tiles;
mod view;

pub use baked::{BakedLight, BakedMood, Glow, PROBE_TEXELS};
#[cfg(not(target_family = "wasm"))]
pub use baking::{BakeDesc, bake};
pub use board_pen::BoardPen;
pub use boards::{Board, Film};
pub use canvas::{Canvas, Picture};
pub use decals::Decal;
#[cfg(not(target_family = "wasm"))]
pub use detail::{Detail, DetailDesc, DetailHost, DetailStats, DetailView};
pub use globe_table::{GlobeData, GlobeTable};
pub use glows::{Glows, Shine};
pub use ground::{
    Forest, Ground, GroundLook, GroundVertex, PATCH_INDICES, PATCH_VERTICES, Relief, Rough, SPLIT_REACH,
    ShownPatch, patch_indices,
};
pub use host::{Actor, SceneHost};
pub use ids::{DecalId, InstanceId, LampId, MaterialId, MeshId};
pub use interior::Interior;
pub use lamps::{Lamp, Panel, Spot};
pub use own_air::OwnAir;
pub use panini::Panini;
pub use particles::{Burst, Impact, ParticleExtras, ParticleKind, ParticleRoom, ParticleShape};
pub use planting::{Planted, Rule, rolling, turf};
pub use roads::{Road, Roads};
pub use scene::{
    Eye, GuiseRoom, Instance, LightSource, Material, MaterialFlags, Motion, Room, SceneDesc, SceneMesh,
    SceneRoom, SceneStats, Skin, SkinPart, Visibility,
};
pub use shader::{EffectStage, MOST_SCREEN_EFFECTS, MOST_SURFACE_SHADERS, ScreenEffect, SurfaceShader};
pub use space::{Globe, MOST_GLOBES, Ring, SeenGlobe, Space, VACUUM_LIGHT};
pub use studio::{Beam, Haze, Studio};
pub use sun::{Environment, Sky};
pub use tiles::{TileDesc, TileHost, TileSpot, Tiles};
pub use view::{Eyes, View};
