use crate::actors::{Actors, Rest};
use crate::backend::{Backend, BufferKind, BufferUse, Filter, Pixels, TextureLayout};
use crate::crowd::Members;
use crate::daylight::Daylight;
use crate::decals::Decals;
use crate::floors::{Bounds, Floors, UNIT, still};
use crate::lamps::Lamps;
use crate::materials::{Layer, Materials};
use crate::meshes::{Batch, Meshes};
use crate::mirrors::Mirrors;
use crate::particles::Particles;
use crate::quality::Quality;
use crate::world::World;
use thrust_asset::{AssetStore, Vertex};
use thrust_core::math::{Affine3A, Vec3};
use thrust_core::{Error, Result, Slots};
use thrust_scene::{
    Actor, Decal, Instance, Material, MaterialId, MeshId, ParticleRoom, SceneDesc, SceneMesh, SceneStats,
};

pub(crate) const COPIES: usize = 3;

pub(crate) struct Scene<B: Backend> {
    pub materials: Materials<B>,
    pub meshes: Meshes<B>,
    pub actors: Actors<B>,
    pub world: World<B>,
    pub lamps: Lamps,
    pub shelter: Daylight,
    pub shelter_map: B::Texture,
    pub mirrors: Mirrors,
    pub floors: Floors,
    pub decals: Decals,
    pub particles: Particles<B>,
    pub visible: Vec<B::Buffer>,
    pub members: Members,
    pub own_meshes: usize,
    material_slots: Slots,
    mesh_slots: Slots,
    instance_slots: Slots,
    alive: Vec<bool>,
    still: Vec<bool>,
    pub stats: SceneStats,
}

fn full(what: &str) -> Error {
    Error::new("render.room", format!("no room for another {what}"))
}

fn unknown(what: &str) -> Error {
    Error::new("raster.scene", format!("unknown {what}"))
}

impl<B: Backend> Scene<B> {
    pub fn new(device: &B, desc: &SceneDesc, store: &AssetStore, quality: &Quality) -> Result<Self> {
        let views = quality.views();
        let rest = Rest::new(desc)?;
        let materials = Materials::new(device, &desc.materials, desc.room.materials, store, quality)?;
        let meshes = Meshes::new(device, desc, &materials, &rest)?;
        let limit = desc.instances.len() + desc.room.instances;
        let models = if desc.particles.capacity > 0 && device.limits().particles {
            desc.particle_extras.models
        } else {
            0
        };
        let most = limit + desc.crowd + models;
        let mut visible = Vec::new();
        for _ in 0..COPIES {
            visible.push(device.buffer(BufferKind::Vertices, most * views * 4, BufferUse::PerFrame)?);
        }
        let triangles =
            |mesh: &SceneMesh| -> usize { mesh.parts.iter().map(|(_, part)| part.triangle_count()).sum() };
        let counts: Vec<_> = desc.meshes.iter().map(triangles).collect();
        let instanced = desc
            .instances
            .iter()
            .map(|instance| counts.get(instance.mesh.0).copied().unwrap_or(0));
        let allowed = !quality.studio && device.limits().shelter;
        let shelter = Daylight::new(desc, quality.roofs, allowed);
        let pixels = shelter.pixels();
        let layout = TextureLayout::plain(Pixels::Rgba8, shelter.size(), Filter::Exact, Some(&pixels));
        let effects = device.limits().effects;
        let thrown = device.limits().particles;
        let nothing = ParticleRoom::default();
        let fires = if thrown && desc.particles.capacity > 0 {
            desc.particle_extras.lamps
        } else {
            0
        };
        let mut scene = Self {
            shelter_map: device.texture(layout)?,
            shelter,
            stats: SceneStats {
                unique_triangles: counts.iter().sum(),
                instanced_triangles: instanced.sum(),
                instances: desc.instances.len(),
                textures: materials.texture_count(),
            },
            world: World::new(device, most, meshes.shapes.len(), views, quality.studio)?,
            actors: Actors::new(device, desc, &rest)?,
            lamps: Lamps::new(
                &desc.lights,
                &desc.lamps,
                desc.room.lamps,
                fires,
                quality.lamps_per_cell,
            ),
            material_slots: Slots::new(desc.materials.len(), desc.room.materials),
            mesh_slots: Slots::new(desc.meshes.len(), desc.room.meshes),
            instance_slots: Slots::new(desc.instances.len(), desc.room.instances),
            alive: vec![false; limit],
            still: vec![false; limit],
            mirrors: Mirrors::new(quality.mirror_scale > 0.0 && effects),
            floors: if desc.particles.capacity > 0 && thrown {
                let bounds = |mesh: usize| meshes.shapes.get(mesh).and_then(|shape| shape.bounds);
                Floors::new(desc, |mesh| bounds(mesh).unwrap_or(Bounds::EMPTY))
            } else {
                Floors::default()
            },
            decals: Decals::new(&[], 0, |_, _, _| ()),
            particles: Particles::new(
                device,
                if thrown { &desc.particles } else { &nothing },
                &desc.particle_extras,
            )?,
            materials,
            meshes,
            visible,
            members: Members::new(limit, desc.crowd, models),
            own_meshes: desc.meshes.len(),
        };
        for (index, material) in desc.materials.iter().enumerate() {
            scene.mirrors.polish(index, material);
        }
        for (index, mesh) in desc.meshes.iter().enumerate() {
            scene.mirrors.learn(index, mesh);
        }
        for (index, instance) in desc.instances.iter().enumerate() {
            if instance.mesh >= MeshId(desc.meshes.len()) {
                return Err(unknown("mesh of an instance"));
            }
            scene.put(index, instance);
        }
        for kind in &desc.particles.kinds {
            scene.check_model(kind)?;
        }
        if effects {
            if desc
                .decals
                .iter()
                .any(|decal| decal.material >= MaterialId(desc.materials.len()))
            {
                return Err(unknown("material of a decal"));
            }
            scene.decals = Decals::new(&desc.decals, desc.room.decals, |bounds, transform, found| {
                scene.receivers(bounds, transform, found);
            });
        }
        Ok(scene)
    }

    pub fn shift(&mut self, way: Vec3) {
        self.world.shift(way);
        self.lamps.shift(way);
        self.shelter.shift(way);
        self.floors.shift(way);
        self.decals.shift(way);
        self.particles.shift(way);
    }

    pub fn batches(&self, view: usize, layer: Layer) -> impl Iterator<Item = Batch<'_>> {
        let parts = self.meshes.parts.iter();
        parts
            .filter(move |part| part.look.layer() == layer && part.indices > 0)
            .filter_map(move |part| {
                let [start, count] = self.world.group(view, part.mesh as usize);
                (count > 0).then_some(Batch { part, start, count })
            })
    }

    fn put(&mut self, index: usize, instance: &Instance) {
        let shape = &mut self.meshes.shapes[instance.mesh.0];
        shape.users += 1;
        let skin = self.actors.motion(index);
        self.world.set(index, instance, shape, skin);
        self.mirrors.put(index, instance.mesh.0);
        self.alive[index] = true;
        self.still[index] = still(instance);
    }

    fn receivers(&self, bounds: &Bounds, transform: &Affine3A, found: &mut Vec<u32>) {
        for index in 0..self.alive.len() {
            if !(self.alive[index] && self.still[index]) || found.len() == found.capacity() {
                continue;
            }
            let Some(own) = self.meshes.shapes[self.world.mesh_of(index)].bounds else {
                continue;
            };
            let matrix = self.world.matrix(index);
            if !own.moved(&matrix).meets(bounds) {
                continue;
            }
            let local = UNIT.moved(&(matrix.inverse() * *transform));
            if own.meets(&local) {
                found.push(index as u32);
            }
        }
    }

    pub fn add_decal(&mut self, decal: &Decal) -> Result<usize> {
        let index = self.material_slots.place(decal.material.0);
        let index = index.filter(|index| self.materials.exists(*index));
        let decal = Decal {
            material: MaterialId(index.ok_or_else(|| unknown("material"))?),
            ..*decal
        };
        let mut decals = std::mem::replace(&mut self.decals, Decals::new(&[], 0, |_, _, _| ()));
        let added = decals.add(&decal, |bounds, transform, found| {
            self.receivers(bounds, transform, found);
        });
        self.decals = decals;
        added
    }

    fn instance(&self, id: usize) -> Option<usize> {
        self.instance_slots
            .place(id)
            .filter(|index| self.alive.get(*index).copied().unwrap_or(false))
    }

    pub fn guide(&mut self, id: usize, transform: Option<Affine3A>) {
        if let Some(index) = self.instance(id) {
            let shape = self.meshes.shapes[self.world.mesh_of(index)];
            self.world.guide(index, transform, &shape);
        }
    }

    pub fn actor(&mut self, id: usize) -> Option<Actor<'_>> {
        let index = self.instance(id)?;
        self.actors.actor(index)
    }

    pub fn pose(&mut self, mesh: usize, part: usize) -> Option<&mut [Vertex]> {
        self.meshes.pose(mesh, part)
    }

    pub fn add_material(&mut self, device: &B, material: &Material) -> Result<usize> {
        let (slot, id) = self.material_slots.take().ok_or_else(|| full("material"))?;
        let index = self.material_slots.first() + slot;
        if let Err(error) = self.materials.set(device, index, material) {
            self.material_slots.release(index);
            return Err(error);
        }
        self.polish(index, material);
        Ok(id)
    }

    fn polish(&mut self, index: usize, material: &Material) {
        if !self.mirrors.polish(index, material) {
            return;
        }
        self.mirrors.clear();
        for instance in (0..self.alive.len()).filter(|index| self.alive[*index]) {
            self.mirrors.put(instance, self.world.mesh_of(instance));
        }
    }

    pub fn set_material(&mut self, device: &B, id: usize, material: &Material) -> Result<()> {
        let index = self.material_slots.place(id);
        let index = index.filter(|index| self.materials.exists(*index));
        let index = index.ok_or_else(|| unknown("material"))?;
        self.materials.set(device, index, material)?;
        self.polish(index, material);
        self.meshes.look_again(&self.materials);
        Ok(())
    }

    pub fn dress(&mut self, device: &B, id: usize, shader: u8, values: [f32; 8]) -> Result<()> {
        let index = self.material_slots.place(id);
        let index = index.filter(|index| self.materials.exists(*index));
        let index = index.ok_or_else(|| unknown("material"))?;
        self.materials.dress(device, index, shader, values)?;
        self.meshes.look_again(&self.materials);
        Ok(())
    }

    pub fn remove_material(&mut self, id: usize) -> Result<()> {
        let index = self
            .material_slots
            .place(id)
            .filter(|index| self.materials.exists(*index))
            .ok_or_else(|| unknown("material"))?;
        self.materials.clear(index);
        self.material_slots.release(index);
        Ok(())
    }

    pub fn add_mesh(&mut self, device: &B, mesh: &SceneMesh) -> Result<usize> {
        let mut parts = Vec::with_capacity(mesh.parts.len());
        for (material, part) in &mesh.parts {
            let index = self.material_slots.place(material.0);
            let index = index.ok_or_else(|| unknown("material"))?;
            parts.push((MaterialId(index), part.clone()));
        }
        let (slot, id) = self.mesh_slots.take().ok_or_else(|| full("mesh"))?;
        let index = self.mesh_slots.first() + slot;
        let mesh = SceneMesh {
            parts,
            flexible: false,
        };
        if let Err(error) = self.meshes.place(device, index, &mesh, &self.materials, None) {
            self.mesh_slots.release(index);
            return Err(error);
        }
        self.mirrors.learn(index, &mesh);
        self.meshes.sort();
        Ok(id)
    }

    pub fn remove_mesh(&mut self, id: usize) -> Result<()> {
        let index = self
            .mesh_slots
            .place(id)
            .filter(|index| self.meshes.shapes.get(*index).is_some_and(|shape| shape.alive))
            .ok_or_else(|| unknown("mesh"))?;
        if self.meshes.shapes[index].users > 0 {
            return Err(Error::new("raster.scene", "the mesh is still used by instances"));
        }
        self.meshes.remove(index);
        self.mirrors.forget(index);
        self.mesh_slots.release(index);
        Ok(())
    }

    pub fn add_instance(&mut self, instance: &Instance) -> Result<usize> {
        let mesh = self
            .mesh_slots
            .place(instance.mesh.0)
            .filter(|index| self.meshes.shapes.get(*index).is_some_and(|shape| shape.alive))
            .ok_or_else(|| unknown("mesh"))?;
        if self.actors.is_skinned(mesh) {
            return Err(Error::new("raster.scene", "actors belong to the loaded scene"));
        }
        let (slot, id) = self.instance_slots.take().ok_or_else(|| full("instance"))?;
        let index = self.instance_slots.first() + slot;
        self.put(
            index,
            &Instance {
                mesh: MeshId(mesh),
                ..*instance
            },
        );
        Ok(id)
    }

    pub fn remove_instance(&mut self, id: usize) -> Result<()> {
        let index = self.instance(id).ok_or_else(|| unknown("instance"))?;
        let mesh = self.world.remove(index);
        self.mirrors.take(index);
        self.meshes.shapes[mesh].users -= 1;
        self.alive[index] = false;
        self.instance_slots.release(index);
        Ok(())
    }

    pub fn buffer_bytes(&self) -> usize {
        let visible = self.visible.iter().map(B::buffer_bytes).sum::<usize>();
        self.materials.buffer_bytes()
            + self.meshes.buffer_bytes()
            + self.actors.bytes()
            + B::texture_bytes(self.world.map())
            + B::texture_bytes(&self.shelter_map)
            + self.shelter.bytes()
            + self.particles.bytes()
            + visible
    }

    pub fn delete(self, device: &B) {
        self.materials.delete(device);
        self.meshes.delete(device);
        self.actors.delete(device);
        self.world.delete(device);
        device.delete_texture(self.shelter_map);
        self.particles.delete(device);
        for buffer in self.visible {
            device.delete_buffer(buffer);
        }
    }
}
