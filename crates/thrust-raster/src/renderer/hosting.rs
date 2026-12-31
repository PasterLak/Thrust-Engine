use super::{Renderer, no_scene};
use crate::Backend;
use crate::backdrops::Shown;
use crate::lamp_shadows::LampShadows;
use crate::scene::Scene;
use crate::soil::Soil;
use std::sync::Arc;
use thrust_asset::{AssetStore, Backdrop, Vertex};
use thrust_core::math::{Affine3A, Vec3};
use thrust_core::world::{Origin, Shift};
use thrust_core::{Error, Result};
use thrust_scene::{
    Actor, Board, Burst, Canvas, Decal, DecalId, Ground, Instance, InstanceId, Lamp, LampId, Material,
    MaterialId, MeshId, OwnAir, ParticleKind, SceneDesc, SceneHost, SceneMesh, SceneStats, Space, Studio,
};

impl<B: Backend> SceneHost for Renderer<B> {
    fn load_scene(&mut self, desc: &SceneDesc, store: &Arc<AssetStore>) -> Result<SceneStats> {
        self.device.make_current()?;
        if let Some(scene) = self.scene.take() {
            scene.delete(&self.device);
        }
        let scene = Scene::new(&self.device, desc, store, &self.quality)?;
        self.device.check("load scene")?;
        let limits = self.device.limits();
        self.origin = Origin::default();
        self.shadows.forget();
        self.lamp_shadows = LampShadows::new(if limits.effects {
            self.quality.lamp_shadows
        } else {
            0
        });
        self.probe.forget();
        Ok(self.scene.insert(scene).stats)
    }

    fn add_mesh(&mut self, mesh: &SceneMesh) -> Result<MeshId> {
        self.device.make_current()?;
        let scene = self.scene.as_mut().ok_or_else(no_scene)?;
        scene.add_mesh(&self.device, mesh).map(MeshId)
    }

    fn remove_mesh(&mut self, mesh: MeshId) -> Result<()> {
        self.scene.as_mut().ok_or_else(no_scene)?.remove_mesh(mesh.0)
    }

    fn add_material(&mut self, material: &Material) -> Result<MaterialId> {
        self.device.make_current()?;
        let scene = self.scene.as_mut().ok_or_else(no_scene)?;
        scene.add_material(&self.device, material).map(MaterialId)
    }

    fn set_material(&mut self, id: MaterialId, material: &Material) -> Result<()> {
        self.device.make_current()?;
        let scene = self.scene.as_mut().ok_or_else(no_scene)?;
        scene.set_material(&self.device, id.0, material)
    }

    fn remove_material(&mut self, material: MaterialId) -> Result<()> {
        self.scene
            .as_mut()
            .ok_or_else(no_scene)?
            .remove_material(material.0)
    }

    fn dress(&mut self, material: MaterialId, shader: Option<usize>, values: [f32; 8]) -> Result<()> {
        let shader = shader.map_or(0, |shader| shader + 1);
        if shader > usize::from(self.surface_shaders) {
            return Err(Error::new("raster.shader", "unknown surface shader"));
        }
        self.device.make_current()?;
        let scene = self.scene.as_mut().ok_or_else(no_scene)?;
        scene.dress(&self.device, material.0, shader as u8, values)
    }

    fn add_instance(&mut self, instance: &Instance) -> Result<InstanceId> {
        self.scene
            .as_mut()
            .ok_or_else(no_scene)?
            .add_instance(instance)
            .map(InstanceId)
    }

    fn remove_instance(&mut self, instance: InstanceId) -> Result<()> {
        self.scene
            .as_mut()
            .ok_or_else(no_scene)?
            .remove_instance(instance.0)
    }

    fn guide(&mut self, instance: InstanceId, transform: Option<Affine3A>) {
        if let Some(scene) = &mut self.scene {
            scene.guide(instance.0, transform);
        }
    }

    fn actor(&mut self, instance: InstanceId) -> Option<Actor<'_>> {
        self.scene.as_mut()?.actor(instance.0)
    }

    fn pose(&mut self, mesh: MeshId, part: usize) -> Option<&mut [Vertex]> {
        self.scene.as_mut()?.pose(mesh.0, part)
    }

    fn add_lamp(&mut self, lamp: &Lamp) -> Result<LampId> {
        self.scene
            .as_mut()
            .ok_or_else(no_scene)?
            .lamps
            .add(lamp)
            .map(LampId)
    }

    fn set_lamp(&mut self, lamp: LampId, look: &Lamp) -> Result<()> {
        self.scene.as_mut().ok_or_else(no_scene)?.lamps.set(lamp.0, look)
    }

    fn remove_lamp(&mut self, lamp: LampId) -> Result<()> {
        self.scene.as_mut().ok_or_else(no_scene)?.lamps.remove(lamp.0)
    }

    fn add_decal(&mut self, decal: &Decal) -> Result<DecalId> {
        self.scene
            .as_mut()
            .ok_or_else(no_scene)?
            .add_decal(decal)
            .map(DecalId)
    }

    fn set_decal(&mut self, decal: DecalId, opacity: f32) -> Result<()> {
        let scene = self.scene.as_mut().ok_or_else(no_scene)?;
        scene.decals.fade(decal.0, opacity)
    }

    fn remove_decal(&mut self, decal: DecalId) -> Result<()> {
        self.scene.as_mut().ok_or_else(no_scene)?.decals.remove(decal.0)
    }

    fn set_particle_kind(&mut self, kind: usize, look: &ParticleKind) -> Result<()> {
        let scene = self.scene.as_mut().ok_or_else(no_scene)?;
        scene.check_model(look)?;
        scene.particles.set_kind(kind, look)
    }

    fn burst(&mut self, burst: &Burst) -> Result<()> {
        self.scene.as_mut().ok_or_else(no_scene)?.particles.burst(burst)
    }

    fn set_backdrop(&mut self, backdrop: Option<&Backdrop>) -> Result<()> {
        self.device.make_current()?;
        let shown = backdrop
            .map(|backdrop| Shown::new(&self.device, backdrop))
            .transpose()?;
        if let Some(old) = std::mem::replace(&mut self.backdrop, shown) {
            self.device.delete_texture(old.texture);
        }
        self.sky.forget();
        self.device.check("set backdrop")
    }

    fn turn_backdrop(&mut self, turn: f32, strength: f32) {
        if let Some(backdrop) = &mut self.backdrop {
            backdrop.turn = turn;
            backdrop.strength = strength.max(0.0);
        }
    }

    fn set_own_air(&mut self, air: Option<OwnAir>) {
        self.own_air = air.map(OwnAir::held);
    }

    fn set_studio(&mut self, studio: Studio) {
        self.studio = studio;
    }

    fn set_space(&mut self, space: Option<&Space>) -> Result<()> {
        self.globes.set(space)
    }

    fn set_ground(&mut self, ground: Option<&Ground>) -> Result<()> {
        self.device.make_current()?;
        if let Some(soil) = self.soil.take() {
            soil.delete(&self.device);
        }
        let Some(ground) = ground else {
            return Ok(());
        };
        let space = self.globes.space();
        let globe = space.and_then(|space| space.globes.get(ground.globe));
        let missing = || Error::new("raster.ground", "a ground needs the globe it lies on");
        self.soil = Some(Soil::new(&self.device, ground, globe.ok_or_else(missing)?)?);
        self.device.check("set ground")
    }

    fn finish_ground(&mut self, eye: Vec3) -> Result<()> {
        self.device.make_current()?;
        self.follow_ground(eye, true)
    }

    fn is_ground_behind(&self) -> bool {
        self.soil.as_ref().is_some_and(Soil::is_behind)
    }

    fn origin(&self) -> Origin {
        self.origin
    }

    fn set_origin(&mut self, origin: Origin) {
        self.origin = origin;
    }

    fn shift(&mut self, shift: Shift) {
        let way = shift.meters();
        self.origin = self.origin.moved(shift);
        if let Some(scene) = &mut self.scene {
            scene.shift(way);
        }
        self.shadows.shift(way);
        self.lamp_shadows.shift(way);
        self.probe.shift(way);
        self.boards.shift(way);
        self.clouds.shift(way);
        if let Some(eye) = &mut self.before {
            eye.place -= way;
        }
        if let Some(soil) = &mut self.soil {
            soil.shift(way);
        }
    }

    fn paint_board(&mut self, index: usize, canvas: &Canvas) -> Result<()> {
        self.device.make_current()?;
        self.boards.paint(&self.device, index, canvas)
    }

    fn place_board(&mut self, index: usize, board: Option<Board>) -> Result<()> {
        self.boards.place(index, board)
    }

    fn show_overlay(&mut self, canvas: Option<&Canvas>) -> Result<()> {
        self.device.make_current()?;
        self.device
            .show_overlay(canvas.map(|canvas| (canvas.size, bytemuck::cast_slice(canvas.pixels()))))
    }

    fn roll(&mut self, radians: f32) {
        self.roll = radians;
    }

    fn resize(&mut self, output: [u32; 2]) -> Result<()> {
        if output == self.device.output() || output.contains(&0) {
            return Ok(());
        }
        self.device.make_current()?;
        self.device.resize(output, &self.scaled())
    }
}
