use super::Renderer;
use crate::live::{Live, limit};
use crate::loading::Scene;
use crate::scene::Decal;
use crate::scene::Lamp;
use crate::scene::{Burst, ParticleKind};
use crate::scene::{Instance, Material, Motion, SceneMesh};
use thrust_core::{Error, Result};
use thrust_gpu::Gpu;

fn no_scene() -> Error {
    Error::new("render.scene", "no scene is loaded")
}

impl Renderer {
    fn inhabited(&mut self) -> Result<&mut Scene> {
        self.paths.samples = 0;
        self.scene.as_mut().ok_or_else(no_scene)
    }

    pub fn add_mesh(&mut self, gpu: &mut Gpu, mesh: &SceneMesh) -> Result<usize> {
        let Scene { live, textures, .. } = self.inhabited()?;
        if mesh.parts.iter().any(|(material, _)| textures.shines(*material)) {
            return Err(fixed_light());
        }
        room(live)?.add_mesh(gpu, mesh, |material| textures.opaque(material))
    }

    pub fn remove_mesh(&mut self, gpu: &mut Gpu, mesh: usize) -> Result<()> {
        room(&mut self.inhabited()?.live)?.remove_mesh(gpu, mesh)
    }

    pub fn add_instance(&mut self, instance: &Instance) -> Result<usize> {
        let Scene {
            live, guides, lamps, ..
        } = self.inhabited()?;
        if lamps.brightens(instance.mesh) {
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
        Ok(added.id)
    }

    pub fn remove_instance(&mut self, instance: usize) -> Result<()> {
        let scene = self.inhabited()?;
        room(&mut scene.live)?.remove_instance(instance)?;
        scene.lamps.forget(instance);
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

    pub fn add_material(&mut self, material: &Material) -> Result<usize> {
        self.drawable(material)?;
        self.inhabited()?.textures.add_material(material)
    }

    pub fn set_material(&mut self, id: usize, material: &Material) -> Result<()> {
        self.drawable(material)?;
        let scene = self.inhabited()?;
        scene.textures.set_material(id, material)?;
        scene.lamps.recolor(id, material);
        Ok(())
    }

    pub fn remove_material(&mut self, id: usize) -> Result<()> {
        self.inhabited()?.textures.remove_material(id)
    }
}

impl Renderer {
    pub fn set_lamp(&mut self, lamp: usize, look: &Lamp) -> Result<()> {
        let scene = self.scene.as_mut().ok_or_else(no_scene)?;
        scene.lamps.set(lamp, look)?;
        if let Some(rooms) = &mut self.rooms {
            rooms.set_lamp(lamp, look);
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

    pub fn set_decal(&mut self, decal: usize, opacity: f32) -> Result<()> {
        self.inhabited()?.decals.set(decal, opacity)
    }

    pub fn add_decal(&mut self, decal: &Decal) -> Result<usize> {
        self.inhabited()?.decals.add(decal)
    }

    pub fn remove_decal(&mut self, decal: usize) -> Result<()> {
        self.inhabited()?.decals.remove(decal)
    }

    pub fn add_lamp(&mut self, lamp: &Lamp) -> Result<usize> {
        self.inhabited()?.lamps.add(lamp)
    }

    pub fn remove_lamp(&mut self, lamp: usize) -> Result<()> {
        self.inhabited()?.lamps.remove(lamp)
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
