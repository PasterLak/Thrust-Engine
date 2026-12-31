use super::Renderer;
use std::sync::Arc;
use thrust_asset::{AssetStore, Backdrop, Vertex};
use thrust_core::Result;
use thrust_core::math::{Affine3A, Vec3};
use thrust_core::world::{Origin, Shift};
use thrust_gpu::Gpu;
use thrust_scene::{
    Actor, Board, Burst, Canvas, Decal, DecalId, Ground, Instance, InstanceId, Lamp, LampId, Material,
    MaterialId, MeshId, OwnAir, ParticleKind, SceneDesc, SceneHost, SceneMesh, SceneStats, Space, Studio,
};

pub struct Traced<'a> {
    renderer: &'a mut Renderer,
    gpu: &'a mut Gpu,
}

impl Renderer {
    pub fn host<'a>(&'a mut self, gpu: &'a mut Gpu) -> Traced<'a> {
        Traced { renderer: self, gpu }
    }
}

impl SceneHost for Traced<'_> {
    fn load_scene(&mut self, desc: &SceneDesc, store: &Arc<AssetStore>) -> Result<SceneStats> {
        self.renderer.load_scene(self.gpu, desc, store)
    }

    fn add_mesh(&mut self, mesh: &SceneMesh) -> Result<MeshId> {
        self.renderer.add_mesh(self.gpu, mesh)
    }

    fn remove_mesh(&mut self, mesh: MeshId) -> Result<()> {
        self.renderer.remove_mesh(self.gpu, mesh)
    }

    fn add_material(&mut self, material: &Material) -> Result<MaterialId> {
        self.renderer.add_material(material)
    }

    fn set_material(&mut self, id: MaterialId, material: &Material) -> Result<()> {
        self.renderer.set_material(id, material)
    }

    fn remove_material(&mut self, id: MaterialId) -> Result<()> {
        self.renderer.remove_material(id)
    }

    fn dress(&mut self, material: MaterialId, shader: Option<usize>, values: [f32; 8]) -> Result<()> {
        self.renderer.dress(material, shader, values)
    }

    fn add_instance(&mut self, instance: &Instance) -> Result<InstanceId> {
        self.renderer.add_instance(instance)
    }

    fn remove_instance(&mut self, instance: InstanceId) -> Result<()> {
        self.renderer.remove_instance(instance)
    }

    fn guide(&mut self, instance: InstanceId, transform: Option<Affine3A>) {
        self.renderer.guide(instance, transform);
    }

    fn actor(&mut self, instance: InstanceId) -> Option<Actor<'_>> {
        self.renderer.actor(instance)
    }

    fn pose(&mut self, mesh: MeshId, part: usize) -> Option<&mut [Vertex]> {
        self.renderer.pose(mesh, part)
    }

    fn add_lamp(&mut self, lamp: &Lamp) -> Result<LampId> {
        self.renderer.add_lamp(lamp)
    }

    fn set_lamp(&mut self, lamp: LampId, look: &Lamp) -> Result<()> {
        self.renderer.set_lamp(lamp, look)
    }

    fn remove_lamp(&mut self, lamp: LampId) -> Result<()> {
        self.renderer.remove_lamp(lamp)
    }

    fn add_decal(&mut self, decal: &Decal) -> Result<DecalId> {
        self.renderer.add_decal(decal)
    }

    fn set_decal(&mut self, decal: DecalId, opacity: f32) -> Result<()> {
        self.renderer.set_decal(decal, opacity)
    }

    fn remove_decal(&mut self, decal: DecalId) -> Result<()> {
        self.renderer.remove_decal(decal)
    }

    fn set_particle_kind(&mut self, kind: usize, look: &ParticleKind) -> Result<()> {
        self.renderer.set_particle_kind(kind, look)
    }

    fn burst(&mut self, burst: &Burst) -> Result<()> {
        self.renderer.burst(burst)
    }

    fn set_backdrop(&mut self, backdrop: Option<&Backdrop>) -> Result<()> {
        self.renderer.set_backdrop(self.gpu, backdrop)
    }

    fn turn_backdrop(&mut self, turn: f32, strength: f32) {
        self.renderer.turn_backdrop(turn, strength);
    }

    fn set_own_air(&mut self, air: Option<OwnAir>) {
        self.renderer.set_own_air(air);
    }

    fn set_studio(&mut self, studio: Studio) {
        self.renderer.set_studio(studio);
    }

    fn set_space(&mut self, space: Option<&Space>) -> Result<()> {
        self.renderer.set_space(self.gpu, space)
    }

    fn set_ground(&mut self, ground: Option<&Ground>) -> Result<()> {
        self.renderer.set_ground(ground)
    }

    fn finish_ground(&mut self, eye: Vec3) -> Result<()> {
        self.renderer.finish_ground(self.gpu, eye)
    }

    fn is_ground_behind(&self) -> bool {
        self.renderer.is_ground_behind()
    }

    fn origin(&self) -> Origin {
        self.renderer.origin()
    }

    fn set_origin(&mut self, origin: Origin) {
        self.renderer.set_origin(origin);
    }

    fn shift(&mut self, shift: Shift) {
        self.renderer.shift(shift);
    }

    fn paint_board(&mut self, index: usize, canvas: &Canvas) -> Result<()> {
        self.renderer.paint_board(self.gpu, index, canvas)
    }

    fn place_board(&mut self, index: usize, board: Option<Board>) -> Result<()> {
        self.renderer.place_board(index, board)
    }

    fn show_overlay(&mut self, canvas: Option<&Canvas>) -> Result<()> {
        self.renderer.show_overlay(self.gpu, canvas)
    }

    fn roll(&mut self, radians: f32) {
        self.renderer.roll(radians);
    }

    fn resize(&mut self, output: [u32; 2]) -> Result<()> {
        self.renderer.resize(self.gpu, output)
    }
}
