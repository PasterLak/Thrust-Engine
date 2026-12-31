use crate::Pose;
use thrust_core::math::Vec3;
use thrust_core::{QuickMap, Result};
use thrust_ecs::{Changed, Component, Entity, Family, QueryState, With, World};
use thrust_scene::SceneHost;

pub trait Shown: Component + Clone + PartialEq {
    type Id: Copy;

    fn add(&self, host: &mut dyn SceneHost, pose: &Pose) -> Result<Self::Id>;
    fn place(&self, host: &mut dyn SceneHost, id: Self::Id, pose: &Pose) -> Result<()>;
    fn remove(host: &mut dyn SceneHost, id: Self::Id) -> Result<()>;

    fn needs_another(&self, _old: &Self) -> bool {
        false
    }
}

type Nested<T> = (With<Pose>, With<T>, With<Family>);

struct Kept<T: Shown> {
    look: T,
    before: Pose,
    now: Pose,
    id: Option<T::Id>,
    waiting: bool,
}

pub struct Follower<T: Shown> {
    kept: QuickMap<Entity, Kept<T>>,
    waiting: Vec<Entity>,
    gone: Vec<T::Id>,
    touched: Vec<Entity>,
    posed: QueryState<Entity, (With<T>, Changed<Pose>)>,
    altered: QueryState<Entity, (With<Pose>, Changed<T>)>,
    nested: QueryState<Entity, Nested<T>>,
    all: QueryState<&'static Pose, With<T>>,
}

impl<T: Shown> Follower<T> {
    pub fn new(world: &mut World) -> Result<Self> {
        Ok(Self {
            kept: QuickMap::default(),
            waiting: Vec::new(),
            gone: Vec::new(),
            touched: Vec::new(),
            posed: world.query()?,
            altered: world.query()?,
            nested: world.query()?,
            all: world.query()?,
        })
    }

    pub fn len(&self) -> usize {
        self.kept.len()
    }

    pub fn is_empty(&self) -> bool {
        self.kept.is_empty()
    }

    pub fn id(&self, entity: Entity) -> Option<T::Id> {
        self.kept.get(&entity)?.id
    }

    pub fn follow(&mut self, world: &mut World) -> Result<()> {
        for entity in &self.waiting {
            if let Some(kept) = self.kept.get_mut(entity) {
                kept.before = kept.now;
            }
        }
        self.touched.clear();
        let touched = &mut self.touched;
        self.posed.on(world)?.each(|entity| touched.push(entity));
        self.altered.on(world)?.each(|entity| touched.push(entity));
        self.nested.on(world)?.each(|entity| touched.push(entity));
        for index in 0..self.touched.len() {
            self.look(world, self.touched[index]);
        }
        let mut count = 0;
        self.all.on(world)?.each_slice(|poses| count += poses.len());
        if count != self.kept.len() {
            let gone = &mut self.gone;
            self.kept.retain(|entity, kept| {
                let stays = world.get::<T>(*entity).is_some() && world.get::<Pose>(*entity).is_some();
                if !stays {
                    gone.extend(kept.id);
                }
                stays
            });
        }
        Ok(())
    }

    fn look(&mut self, world: &World, entity: Entity) {
        let (Some(look), Some(pose)) = (world.get::<T>(entity), Pose::in_world(world, entity)) else {
            return;
        };
        let kept = self.kept.entry(entity).or_insert_with(|| {
            self.waiting.push(entity);
            Kept {
                look: look.clone(),
                before: pose,
                now: pose,
                id: None,
                waiting: true,
            }
        });
        if kept.look != *look {
            if look.needs_another(&kept.look) {
                self.gone.extend(kept.id.take());
            }
            kept.look = look.clone();
        } else if kept.now == pose {
            return;
        }
        kept.now = pose;
        if !std::mem::replace(&mut kept.waiting, true) {
            self.waiting.push(entity);
        }
    }

    pub fn leap(&mut self, entity: Entity) {
        if let Some(kept) = self.kept.get_mut(&entity) {
            kept.before = kept.now;
        }
    }

    pub fn shift(&mut self, way: Vec3) {
        for kept in self.kept.values_mut() {
            kept.before.position -= way;
            kept.now.position -= way;
        }
    }

    pub fn forget(&mut self) {
        self.gone.clear();
        self.waiting.clear();
        for (entity, kept) in &mut self.kept {
            (kept.id, kept.waiting) = (None, true);
            self.waiting.push(*entity);
        }
        self.waiting.sort_unstable();
    }

    pub fn show(&mut self, host: &mut dyn SceneHost, part: f32) -> Result<()> {
        while let Some(id) = self.gone.pop() {
            T::remove(host, id)?;
        }
        let mut index = 0;
        while index < self.waiting.len() {
            let Some(kept) = self.kept.get_mut(&self.waiting[index]) else {
                self.waiting.swap_remove(index);
                continue;
            };
            let pose = kept.before.between(&kept.now, part);
            match kept.id {
                Some(id) => kept.look.place(host, id, &pose)?,
                None => kept.id = Some(kept.look.add(host, &pose)?),
            }
            if kept.before == kept.now {
                kept.waiting = false;
                self.waiting.swap_remove(index);
            } else {
                index += 1;
            }
        }
        Ok(())
    }
}
