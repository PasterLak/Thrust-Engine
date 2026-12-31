use crate::{
    Board, Burst, Canvas, Decal, Ground, Instance, Lamp, Material, OwnAir, ParticleKind, SceneDesc,
    SceneMesh, SceneStats, Space, Studio,
};
use std::sync::Arc;
use thrust_asset::{AssetStore, Backdrop, Vertex};
use thrust_core::Result;
use thrust_core::math::{Affine3A, Vec3};
use thrust_core::world::{Origin, Shift};

pub struct Actor<'a> {
    pub bones: &'a mut [Affine3A],
    pub morphs: &'a mut [f32],
}

pub trait SceneHost {
    fn load_scene(&mut self, desc: &SceneDesc, store: &Arc<AssetStore>) -> Result<SceneStats>;

    fn add_mesh(&mut self, mesh: &SceneMesh) -> Result<usize>;
    fn remove_mesh(&mut self, mesh: usize) -> Result<()>;
    fn add_material(&mut self, material: &Material) -> Result<usize>;
    fn set_material(&mut self, id: usize, material: &Material) -> Result<()>;
    fn remove_material(&mut self, id: usize) -> Result<()>;
    fn dress(&mut self, material: usize, shader: Option<usize>, values: [f32; 8]) -> Result<()>;
    fn add_instance(&mut self, instance: &Instance) -> Result<usize>;
    fn remove_instance(&mut self, instance: usize) -> Result<()>;
    fn guide(&mut self, instance: usize, transform: Option<Affine3A>);
    fn actor(&mut self, instance: usize) -> Option<Actor<'_>>;
    fn pose(&mut self, mesh: usize, part: usize) -> Option<&mut [Vertex]>;

    fn add_lamp(&mut self, lamp: &Lamp) -> Result<usize>;
    fn set_lamp(&mut self, lamp: usize, look: &Lamp) -> Result<()>;
    fn remove_lamp(&mut self, lamp: usize) -> Result<()>;
    fn add_decal(&mut self, decal: &Decal) -> Result<usize>;
    fn set_decal(&mut self, decal: usize, opacity: f32) -> Result<()>;
    fn remove_decal(&mut self, decal: usize) -> Result<()>;
    fn set_particle_kind(&mut self, kind: usize, look: &ParticleKind) -> Result<()>;
    fn burst(&mut self, burst: &Burst) -> Result<()>;

    fn set_backdrop(&mut self, backdrop: Option<&Backdrop>) -> Result<()>;
    fn turn_backdrop(&mut self, turn: f32, strength: f32);
    fn set_own_air(&mut self, air: Option<OwnAir>);
    fn set_studio(&mut self, studio: Studio);
    fn set_space(&mut self, space: Option<&Space>) -> Result<()>;
    fn set_ground(&mut self, ground: Option<&Ground>) -> Result<()>;
    fn finish_ground(&mut self, eye: Vec3) -> Result<()>;
    fn is_ground_behind(&self) -> bool;

    fn origin(&self) -> Origin;
    fn set_origin(&mut self, origin: Origin);
    fn shift(&mut self, shift: Shift);

    fn paint_board(&mut self, index: usize, canvas: &Canvas) -> Result<()>;
    fn place_board(&mut self, index: usize, board: Option<Board>) -> Result<()>;
    fn show_overlay(&mut self, canvas: Option<&Canvas>) -> Result<()>;
    fn roll(&mut self, radians: f32);
    fn resize(&mut self, output: [u32; 2]) -> Result<()>;
}
