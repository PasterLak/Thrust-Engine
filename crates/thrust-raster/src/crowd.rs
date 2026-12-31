use crate::backend::Backend;
use crate::scene::Scene;
use crate::world::Look;
use thrust_core::math::Affine3A;
use thrust_core::{Error, Result};
use thrust_scene::{MeshId, ParticleKind};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wear {
    Mesh(usize),
    Guise(usize),
}

pub(crate) struct Members {
    pub worn: Vec<Option<Wear>>,
    pub first: usize,
    pub own: usize,
}

pub struct Crowd<'a, B: Backend> {
    scene: &'a mut Scene<B>,
}

impl Members {
    pub fn new(first: usize, count: usize, models: usize) -> Self {
        Self {
            worn: vec![None; count + models],
            first,
            own: count,
        }
    }
}

impl<'a, B: Backend> Crowd<'a, B> {
    pub(crate) fn new(scene: &'a mut Scene<B>) -> Self {
        Self { scene }
    }

    pub fn len(&self) -> usize {
        self.scene.members.own
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn place(&mut self, member: usize, mesh: MeshId, transform: &Affine3A, _tint: [u8; 4]) {
        if member < self.len() {
            self.scene.clothe(member, Wear::Mesh(mesh.0), transform);
        }
    }

    pub fn wear(&mut self, member: usize, guise: usize, transform: &Affine3A, _tint: [u8; 4]) {
        if member < self.len() {
            self.scene.clothe(member, Wear::Guise(guise), transform);
        }
    }

    pub fn hide(&mut self, member: usize) {
        if member < self.len() {
            self.scene.unclothe(member);
        }
    }

    pub fn trim(&mut self, members: usize) {
        for member in members..self.len() {
            self.scene.unclothe(member);
        }
    }
}

impl<B: Backend> Scene<B> {
    fn mesh_worn(&self, wear: Wear) -> Option<usize> {
        match wear {
            Wear::Mesh(mesh) => Some(mesh).filter(|mesh| *mesh < self.own_meshes),
            Wear::Guise(guise) => self.actors.guise_mesh(guise),
        }
    }

    fn clothe(&mut self, member: usize, wear: Wear, matrix: &Affine3A) {
        let (Some(mesh), Some(old)) = (self.mesh_worn(wear), self.members.worn.get(member).copied()) else {
            return;
        };
        if !self.meshes.shapes[mesh].alive {
            return;
        }
        if old != Some(wear) {
            self.release(old);
            self.meshes.shapes[mesh].users += 1;
            self.members.worn[member] = Some(wear);
        }
        let motion = match wear {
            Wear::Guise(guise) => self.actors.guise_motion(guise),
            Wear::Mesh(_) => None,
        };
        let look = Look {
            mesh,
            motion: motion.unwrap_or([0.0; 4]),
            skinned: motion.is_some(),
        };
        self.world.dress(self.members.first + member, &look, matrix);
    }

    fn release(&mut self, wear: Option<Wear>) {
        if let Some(mesh) = wear.and_then(|wear| self.mesh_worn(wear)) {
            self.meshes.shapes[mesh].users -= 1;
        }
    }

    fn unclothe(&mut self, member: usize) {
        if let Some(old) = self.members.worn.get_mut(member).and_then(Option::take) {
            self.release(Some(old));
            self.world.undress(self.members.first + member);
        }
    }

    pub fn check_model(&self, kind: &ParticleKind) -> Result<()> {
        let known = |mesh: MeshId| mesh.0 < self.own_meshes && !self.actors.is_skinned(mesh.0);
        if kind.model.is_none_or(known) {
            return Ok(());
        }
        Err(Error::new("render.unknown", "unknown model of particles"))
    }

    pub fn float(&mut self) {
        self.lamps.burn(self.particles.fires());
        let first = self.members.own;
        for slot in 0..self.particles.model_count() {
            match self.particles.model(slot) {
                Some((mesh, matrix)) => self.clothe(first + slot, Wear::Mesh(mesh), &matrix),
                None => self.unclothe(first + slot),
            }
        }
    }

    pub fn fit_members(&mut self) {
        for (index, worn) in (self.members.first..).zip(&self.members.worn) {
            let sphere = match worn {
                Some(Wear::Guise(guise)) => self.actors.guise_sphere(*guise),
                Some(Wear::Mesh(mesh)) => {
                    let shape = &self.meshes.shapes[*mesh];
                    Some((shape.center, shape.radius))
                }
                None => None,
            };
            if let Some((center, radius)) = sphere {
                self.world.fit(index, center, radius);
            }
        }
    }
}
