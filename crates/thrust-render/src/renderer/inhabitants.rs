use super::Renderer;
use crate::live::{Live, limit};
use crate::loading::Scene;
use crate::scene::{Burst, Decal, Instance, Lamp, Material, Motion, ParticleKind, SceneMesh};
use thrust_core::{Error, Result};
use thrust_gpu::Gpu;
use thrust_scene::{DecalId, InstanceId, LampId, MaterialId, MeshId};

fn no_scene() -> Error {
    Error::new("render.scene", "no scene is loaded")
}

impl Renderer {
    fn inhabited(&mut self) -> Result<&mut Scene> {
        self.paths.samples = 0;
        self.scene.as_mut().ok_or_else(no_scene)
    }

    pub fn add_mesh(&mut self, gpu: &mut Gpu, mesh: &SceneMesh) -> Result<MeshId> {
        let Scene { live, textures, .. } = self.inhabited()?;
        if mesh.parts.iter().any(|(material, _)| textures.shines(material.0)) {
            return Err(fixed_light());
        }
        room(live)?
            .add_mesh(gpu, mesh, |material| textures.opaque(material))
            .map(MeshId)
    }

    pub fn remove_mesh(&mut self, gpu: &mut Gpu, mesh: MeshId) -> Result<()> {
        room(&mut self.inhabited()?.live)?.remove_mesh(gpu, mesh.0)
    }

    pub fn add_instance(&mut self, instance: &Instance) -> Result<InstanceId> {
        let Scene {
            live, guides, lamps, ..
        } = self.inhabited()?;
        if lamps.brightens(instance.mesh.0) {
            return Err(fixed_light());
        }
        let added = room(live)?.add_instance(instance, guides.spawned())?;
        if instance.motion == Motion::Guided {
            guides.spawn(
                added.slot,
                instance.transform,
                added.shape,
                instance.visibility.mask(),
            );
        }
        Ok(InstanceId(added.id))
    }

    pub fn remove_instance(&mut self, instance: InstanceId) -> Result<()> {
        let scene = self.inhabited()?;
        room(&mut scene.live)?.remove_instance(instance.0)?;
        scene.lamps.forget(instance.0);
        Ok(())
    }

    fn drawable(&self, material: &Material) -> Result<()> {
        let needs = material.needs();
        if self.pipelines.features().contains(needs) {
            return Ok(());
        }
        Err(Error::new(
            "render.features",
            format!("the material needs {needs:?}, more than the renderer was prepared for"),
        ))
    }

    pub fn add_material(&mut self, material: &Material) -> Result<MaterialId> {
        self.drawable(material)?;
        self.inhabited()?.textures.add_material(material).map(MaterialId)
    }

    pub fn set_material(&mut self, id: MaterialId, material: &Material) -> Result<()> {
        self.drawable(material)?;
        let scene = self.inhabited()?;
        scene.textures.set_material(id.0, material)?;
        scene.lamps.recolor(id.0, material);
        Ok(())
    }

    pub fn remove_material(&mut self, id: MaterialId) -> Result<()> {
        self.inhabited()?.textures.remove_material(id.0)
    }
}

impl Renderer {
    pub fn set_lamp(&mut self, lamp: LampId, look: &Lamp) -> Result<()> {
        let scene = self.scene.as_mut().ok_or_else(no_scene)?;
        scene.lamps.set(lamp.0, look)?;
        if let Some(rooms) = &mut self.rooms {
            rooms.set_lamp(lamp.0, look);
        }
        Ok(())
    }

    pub fn burst(&mut self, burst: &Burst) -> Result<()> {
        let scene = self.scene.as_mut().ok_or_else(no_scene)?;
        scene.particles.burst(burst)
    }

    pub fn set_particle_kind(&mut self, kind: usize, look: &ParticleKind) -> Result<()> {
        let scene = self.inhabited()?;
        let guides = &scene.guides;
        scene.particles.set_kind(kind, look, |mesh| guides.shape(mesh))
    }

    pub fn set_decal(&mut self, decal: DecalId, opacity: f32) -> Result<()> {
        self.inhabited()?.decals.set(decal.0, opacity)
    }

    pub fn add_decal(&mut self, decal: &Decal) -> Result<DecalId> {
        self.inhabited()?.decals.add(decal).map(DecalId)
    }

    pub fn remove_decal(&mut self, decal: DecalId) -> Result<()> {
        self.inhabited()?.decals.remove(decal.0)
    }

    pub fn add_lamp(&mut self, lamp: &Lamp) -> Result<LampId> {
        self.inhabited()?.lamps.add(lamp).map(LampId)
    }

    pub fn remove_lamp(&mut self, lamp: LampId) -> Result<()> {
        self.inhabited()?.lamps.remove(lamp.0)
    }
}

fn fixed_light() -> Error {
    Error::new(
        "render.light_mesh",
        "a mesh that lights the scene must be part of it",
    )
}

fn room(live: &mut Option<Live>) -> Result<&mut Live> {
    live.as_mut().ok_or_else(|| limit("anything new"))
}
