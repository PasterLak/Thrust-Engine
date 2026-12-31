use super::Renderer;
use crate::Backend;
use std::sync::Arc;
use thrust_asset::{AssetStore, Backdrop, Vertex};
use thrust_core::Result;
use thrust_core::math::{Affine3A, Vec3};
use thrust_core::world::{Origin, Shift};
use thrust_scene::{
    Actor, Board, Burst, Canvas, Decal, Ground, Instance, Lamp, Material, OwnAir, ParticleKind, SceneDesc,
    SceneHost, SceneMesh, SceneStats, Space, Studio,
};

impl<B: Backend> SceneHost for Renderer<B> {
    fn load_scene(&mut self, desc: &SceneDesc, store: &Arc<AssetStore>) -> Result<SceneStats> {
        Renderer::load_scene(self, desc, store)
    }

    fn add_mesh(&mut self, mesh: &SceneMesh) -> Result<usize> {
        Renderer::add_mesh(self, mesh)
    }

    fn remove_mesh(&mut self, mesh: usize) -> Result<()> {
        Renderer::remove_mesh(self, mesh)
    }

    fn add_material(&mut self, material: &Material) -> Result<usize> {
        Renderer::add_material(self, material)
    }

    fn set_material(&mut self, id: usize, material: &Material) -> Result<()> {
        Renderer::set_material(self, id, material)
    }

    fn remove_material(&mut self, id: usize) -> Result<()> {
        Renderer::remove_material(self, id)
    }

    fn dress(&mut self, material: usize, shader: Option<usize>, values: [f32; 8]) -> Result<()> {
        Renderer::dress(self, material, shader, values)
    }

    fn add_instance(&mut self, instance: &Instance) -> Result<usize> {
        Renderer::add_instance(self, instance)
    }

    fn remove_instance(&mut self, instance: usize) -> Result<()> {
        Renderer::remove_instance(self, instance)
    }

    fn guide(&mut self, instance: usize, transform: Option<Affine3A>) {
        Renderer::guide(self, instance, transform);
    }

    fn actor(&mut self, instance: usize) -> Option<Actor<'_>> {
        Renderer::actor(self, instance)
    }

    fn pose(&mut self, mesh: usize, part: usize) -> Option<&mut [Vertex]> {
        Renderer::pose(self, mesh, part)
    }

    fn add_lamp(&mut self, lamp: &Lamp) -> Result<usize> {
        Renderer::add_lamp(self, lamp)
    }

    fn set_lamp(&mut self, lamp: usize, look: &Lamp) -> Result<()> {
        Renderer::set_lamp(self, lamp, look)
    }

    fn remove_lamp(&mut self, lamp: usize) -> Result<()> {
        Renderer::remove_lamp(self, lamp)
    }

    fn add_decal(&mut self, decal: &Decal) -> Result<usize> {
        Renderer::add_decal(self, decal)
    }

    fn set_decal(&mut self, decal: usize, opacity: f32) -> Result<()> {
        Renderer::set_decal(self, decal, opacity)
    }

    fn remove_decal(&mut self, decal: usize) -> Result<()> {
        Renderer::remove_decal(self, decal)
    }

    fn set_particle_kind(&mut self, kind: usize, look: &ParticleKind) -> Result<()> {
        Renderer::set_particle_kind(self, kind, look)
    }

    fn burst(&mut self, burst: &Burst) -> Result<()> {
        Renderer::burst(self, burst)
    }

    fn set_backdrop(&mut self, backdrop: Option<&Backdrop>) -> Result<()> {
        Renderer::set_backdrop(self, backdrop)
    }

    fn turn_backdrop(&mut self, turn: f32, strength: f32) {
        Renderer::turn_backdrop(self, turn, strength);
    }

    fn set_own_air(&mut self, air: Option<OwnAir>) {
        Renderer::set_own_air(self, air);
    }

    fn set_studio(&mut self, studio: Studio) {
        Renderer::set_studio(self, studio);
    }

    fn set_space(&mut self, space: Option<&Space>) -> Result<()> {
        Renderer::set_space(self, space)
    }

    fn set_ground(&mut self, ground: Option<&Ground>) -> Result<()> {
        Renderer::set_ground(self, ground)
    }

    fn finish_ground(&mut self, eye: Vec3) -> Result<()> {
        Renderer::finish_ground(self, eye)
    }

    fn is_ground_behind(&self) -> bool {
        Renderer::is_ground_behind(self)
    }

    fn origin(&self) -> Origin {
        Renderer::origin(self)
    }

    fn set_origin(&mut self, origin: Origin) {
        Renderer::set_origin(self, origin);
    }

    fn shift(&mut self, shift: Shift) {
        Renderer::shift(self, shift);
    }

    fn paint_board(&mut self, index: usize, canvas: &Canvas) -> Result<()> {
        Renderer::paint_board(self, index, canvas)
    }

    fn place_board(&mut self, index: usize, board: Option<Board>) -> Result<()> {
        Renderer::place_board(self, index, board)
    }

    fn show_overlay(&mut self, canvas: Option<&Canvas>) -> Result<()> {
        Renderer::show_overlay(self, canvas)
    }

    fn roll(&mut self, radians: f32) {
        Renderer::roll(self, radians);
    }

    fn resize(&mut self, output: [u32; 2]) -> Result<()> {
        Renderer::resize(self, output)
    }
}
