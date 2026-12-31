use std::collections::BTreeMap;
use std::sync::Arc;
use thrust_asset::{AssetStore, Backdrop, Vertex};
use thrust_core::math::{Affine3A, Vec3};
use thrust_core::world::{Origin, Shift};
use thrust_core::{Error, Result};
use thrust_scene::{
    Actor, Board, Burst, Canvas, Decal, DecalId, Ground, Instance, InstanceId, Lamp, LampId, Material,
    MaterialId, MeshId, OwnAir, ParticleKind, SceneDesc, SceneHost, SceneMesh, SceneStats, Space, Studio,
};

#[derive(Default)]
pub struct Fake {
    pub instances: BTreeMap<usize, Option<Affine3A>>,
    pub lamps: BTreeMap<usize, Lamp>,
    pub guided: usize,
    next: usize,
}

impl SceneHost for Fake {
    fn load_scene(&mut self, _: &SceneDesc, _: &Arc<AssetStore>) -> Result<SceneStats> {
        unimplemented!("load_scene")
    }

    fn add_mesh(&mut self, _: &SceneMesh) -> Result<MeshId> {
        unimplemented!("add_mesh")
    }

    fn remove_mesh(&mut self, _: MeshId) -> Result<()> {
        unimplemented!("remove_mesh")
    }

    fn add_material(&mut self, _: &Material) -> Result<MaterialId> {
        unimplemented!("add_material")
    }

    fn set_material(&mut self, _: MaterialId, _: &Material) -> Result<()> {
        unimplemented!("set_material")
    }

    fn remove_material(&mut self, _: MaterialId) -> Result<()> {
        unimplemented!("remove_material")
    }

    fn dress(&mut self, _: MaterialId, _: Option<usize>, _: [f32; 8]) -> Result<()> {
        unimplemented!("dress")
    }

    fn add_instance(&mut self, instance: &Instance) -> Result<InstanceId> {
        self.next += 1;
        self.instances.insert(self.next, Some(instance.transform));
        Ok(InstanceId(self.next))
    }

    fn remove_instance(&mut self, instance: InstanceId) -> Result<()> {
        self.instances
            .remove(&instance.0)
            .map(|_| ())
            .ok_or_else(|| Error::new("test.instance", instance))
    }

    fn guide(&mut self, instance: InstanceId, transform: Option<Affine3A>) {
        self.guided += 1;
        self.instances.insert(instance.0, transform);
    }

    fn actor(&mut self, _: InstanceId) -> Option<Actor<'_>> {
        unimplemented!("actor")
    }

    fn pose(&mut self, _: MeshId, _: usize) -> Option<&mut [Vertex]> {
        unimplemented!("pose")
    }

    fn add_lamp(&mut self, lamp: &Lamp) -> Result<LampId> {
        self.next += 1;
        self.lamps.insert(self.next, *lamp);
        Ok(LampId(self.next))
    }

    fn set_lamp(&mut self, lamp: LampId, look: &Lamp) -> Result<()> {
        self.lamps.insert(lamp.0, *look);
        Ok(())
    }

    fn remove_lamp(&mut self, lamp: LampId) -> Result<()> {
        self.lamps
            .remove(&lamp.0)
            .map(|_| ())
            .ok_or_else(|| Error::new("test.lamp", lamp))
    }

    fn add_decal(&mut self, _: &Decal) -> Result<DecalId> {
        unimplemented!("add_decal")
    }

    fn set_decal(&mut self, _: DecalId, _: f32) -> Result<()> {
        unimplemented!("set_decal")
    }

    fn remove_decal(&mut self, _: DecalId) -> Result<()> {
        unimplemented!("remove_decal")
    }

    fn set_particle_kind(&mut self, _: usize, _: &ParticleKind) -> Result<()> {
        unimplemented!("set_particle_kind")
    }

    fn burst(&mut self, _: &Burst) -> Result<()> {
        unimplemented!("burst")
    }

    fn set_backdrop(&mut self, _: Option<&Backdrop>) -> Result<()> {
        unimplemented!("set_backdrop")
    }

    fn turn_backdrop(&mut self, _: f32, _: f32) {
        unimplemented!("turn_backdrop")
    }

    fn set_own_air(&mut self, _: Option<OwnAir>) {
        unimplemented!("set_own_air")
    }

    fn set_studio(&mut self, _: Studio) {
        unimplemented!("set_studio")
    }

    fn set_space(&mut self, _: Option<&Space>) -> Result<()> {
        unimplemented!("set_space")
    }

    fn set_ground(&mut self, _: Option<&Ground>) -> Result<()> {
        unimplemented!("set_ground")
    }

    fn finish_ground(&mut self, _: Vec3) -> Result<()> {
        unimplemented!("finish_ground")
    }

    fn is_ground_behind(&self) -> bool {
        unimplemented!("is_ground_behind")
    }

    fn origin(&self) -> Origin {
        unimplemented!("origin")
    }

    fn set_origin(&mut self, _: Origin) {
        unimplemented!("set_origin")
    }

    fn shift(&mut self, _: Shift) {
        unimplemented!("shift")
    }

    fn paint_board(&mut self, _: usize, _: &Canvas) -> Result<()> {
        unimplemented!("paint_board")
    }

    fn place_board(&mut self, _: usize, _: Option<Board>) -> Result<()> {
        unimplemented!("place_board")
    }

    fn show_overlay(&mut self, _: Option<&Canvas>) -> Result<()> {
        unimplemented!("show_overlay")
    }

    fn roll(&mut self, _: f32) {
        unimplemented!("roll")
    }

    fn resize(&mut self, _: [u32; 2]) -> Result<()> {
        unimplemented!("resize")
    }
}
