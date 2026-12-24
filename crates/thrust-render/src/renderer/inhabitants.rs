use super::Renderer;
use crate::live::{Live, limit};
use crate::loading::Scene;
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
        room(live)?.add_mesh(gpu, mesh, |material| textures.opaque(material))
    }

    pub fn remove_mesh(&mut self, gpu: &mut Gpu, mesh: usize) -> Result<()> {
        room(&mut self.inhabited()?.live)?.remove_mesh(gpu, mesh)
    }

    pub fn add_instance(&mut self, instance: &Instance) -> Result<usize> {
        let Scene { live, guides, .. } = self.inhabited()?;
        let (slot, id) = room(live)?.add_instance(instance, guides.spawned())?;
        if instance.motion == Motion::Guided {
            guides.spawn(slot, instance.transform, instance.visibility.mask());
        }
        Ok(id)
    }

    pub fn remove_instance(&mut self, instance: usize) -> Result<()> {
        room(&mut self.inhabited()?.live)?.remove_instance(instance)
    }

    pub fn add_material(&mut self, material: &Material) -> Result<usize> {
        self.inhabited()?.textures.add_material(material)
    }

    pub fn set_material(&mut self, id: usize, material: &Material) -> Result<()> {
        self.inhabited()?.textures.set_material(id, material)
    }

    pub fn remove_material(&mut self, id: usize) -> Result<()> {
        self.inhabited()?.textures.remove_material(id)
    }
}

fn room(live: &mut Option<Live>) -> Result<&mut Live> {
    live.as_mut().ok_or_else(|| limit("anything new"))
}
