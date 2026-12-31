use super::Renderer;
use super::eyes::SecondEye;
use super::shaders::Shader;
use crate::crowd::Crowd;
use crate::dresses::Dresses;
use crate::loading::{STALE_FRAMES, Scene};
use crate::materials::check_layers;
use crate::place::Place;
use crate::references::check_references;
use crate::ripples::Ripples;
use crate::scene::{MaterialFlags, SceneDesc, SceneStats};
use crate::shroud::{Shroud, ShroudDesc};
use std::sync::Arc;
use thrust_asset::{AssetStore, Vertex};
use thrust_core::math::{Affine3A, Vec3};
use thrust_core::world::Origin;
use thrust_core::{Error, Result};
use thrust_gpu::Gpu;
use thrust_scene::{Actor, InstanceId, MaterialId, MeshId};

impl Renderer {
    pub fn unload_scene(&mut self, gpu: &mut Gpu) -> Result<()> {
        if let Some(mut scene) = self.scene.take() {
            self.graph.forget();
            scene.textures.drop_all(gpu);
        }
        match self.scene_scope.take() {
            Some(scope) => gpu.release_scope(scope),
            None => Ok(()),
        }
    }

    pub fn load_scene(
        &mut self,
        gpu: &mut Gpu,
        desc: &SceneDesc,
        store: &Arc<AssetStore>,
    ) -> Result<SceneStats> {
        let needs = MaterialFlags::needs(desc);
        if !self.pipelines.features().contains(needs) {
            return Err(Error::new(
                "render.features",
                format!("the scene needs {needs:?}, more than the renderer was prepared for"),
            ));
        }
        check_references(desc)?;
        check_layers(&desc.materials)?;
        self.unload_scene(gpu)?;
        let place = if self.rooms.is_some() {
            Place::Rooms
        } else if self.studio.is_some() {
            Place::Studio
        } else {
            Place::World
        };
        let dressed = self.pipelines.looks > 0;
        let (scene, scope) = gpu.scoped(|gpu| {
            let mut scene = Scene::new(gpu, desc, store, place)?;
            if dressed {
                scene.dresses = Some(Dresses::new(gpu, desc.materials.len() + desc.room.materials)?);
            }
            Ok(scene)
        })?;
        if !gpu.caps().rays && !scene.rasterizes() {
            gpu.release_scope(scope)?;
            return Err(Error::new(
                "render.rays",
                "without ray tracing a scene needs mesh shaders and may not hold live meshes or ground patches",
            ));
        }
        if let Some(rooms) = &mut self.rooms {
            rooms.enter(desc);
        }
        self.scene_scope = Some(scope);
        if scene.windowed && gpu.caps().rays {
            self.pipelines.ensure(gpu, Shader::Windows)?;
        }
        let stats = scene.stats;
        if desc
            .materials
            .iter()
            .any(|material| material.flags.contains(MaterialFlags::SEA))
        {
            self.targets.ensure_sea(gpu)?;
            if self.ripples.is_none() {
                self.ripples = Some(Ripples::new(gpu)?);
            }
        }
        self.scene = Some(scene);
        self.origin = Origin::default();
        (self.home, self.waiting_shift) = (Vec3::ZERO, None);
        self.previous = None;
        let states = self.second.iter_mut().chain(&mut self.panes);
        states.for_each(SecondEye::forget);
        Ok(stats)
    }

    pub fn pose(&mut self, mesh: MeshId, part: usize) -> Option<&mut [Vertex]> {
        let poses = &mut self.scene.as_mut()?.poses;
        let index = poses
            .binary_search_by_key(&(mesh, part), |pose| (MeshId(pose.mesh), pose.part))
            .ok()?;
        let pose = &mut poses[index];
        pose.stale = STALE_FRAMES;
        Some(&mut pose.vertices)
    }

    pub fn reshape(&mut self, mesh: MeshId, part: usize) -> Option<&mut [Vertex]> {
        let poses = &mut self.scene.as_mut()?.poses;
        let index = poses
            .binary_search_by_key(&(mesh, part), |pose| (MeshId(pose.mesh), pose.part))
            .ok()?;
        poses[index].reshaped = true;
        self.pose(mesh, part)
    }

    pub fn guide(&mut self, instance: InstanceId, transform: Option<Affine3A>) {
        if let Some(rooms) = &mut self.rooms {
            rooms.shadows.place(instance.0, transform);
        }
        if let Some(scene) = &mut self.scene {
            scene.lamps.follow(instance.0, transform.as_ref());
            match &scene.live {
                Some(live) if live.is_live(instance.0) => {
                    if let Some(slot) = live.slot(instance.0) {
                        scene.guides.place_spawned(slot, transform);
                    }
                }
                _ => scene.guides.place(instance.0, transform),
            }
        }
    }

    pub fn actor(&mut self, instance: InstanceId) -> Option<Actor<'_>> {
        self.scene.as_mut()?.actors.actor(instance.0)
    }

    pub fn guise(&mut self, guise: usize, fresh: bool) -> Option<Actor<'_>> {
        let scene = self.scene.as_mut()?;
        scene.actors.guise(scene.first_guise + guise, fresh)
    }

    pub fn crowd(&mut self) -> Option<Crowd<'_>> {
        self.scene.as_mut().map(|scene| scene.guides.crowd())
    }

    pub fn tint(&mut self, instance: InstanceId, tint: [u8; 4]) {
        if let Some(scene) = &mut self.scene {
            scene.placement.tint(instance.0, tint);
        }
    }

    pub fn hide(&mut self, instance: InstanceId) {
        if let Some(scene) = &mut self.scene {
            scene.placement.hide(instance.0);
        }
    }

    pub fn replace(&mut self, instance: InstanceId, mesh: MeshId, transform: &Affine3A, tint: [u8; 4]) {
        if let Some(scene) = &mut self.scene
            && let Some(shape) = scene.guides.shape(mesh.0)
        {
            scene.placement.replace(instance.0, shape, transform, tint);
        }
    }

    pub fn recolor(&mut self, material: MaterialId, color: [f32; 3]) {
        if let Some(scene) = &mut self.scene {
            scene.textures.recolor(material.0, color);
        }
    }

    pub fn set_shroud(&mut self, gpu: &mut Gpu, desc: Option<&ShroudDesc>) -> Result<()> {
        if let Some(old) = self.shroud.take() {
            old.release(gpu)?;
        }
        self.shroud = desc.map(|desc| Shroud::new(gpu, desc)).transpose()?;
        Ok(())
    }

    pub fn shade(&mut self, values: &[u8]) {
        if let Some(shroud) = &mut self.shroud {
            shroud.set(values);
        }
    }
}
