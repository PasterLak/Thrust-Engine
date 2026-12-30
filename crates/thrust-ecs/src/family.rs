use crate::component::Component;
use crate::entity::Entity;
use crate::wire::{corrupt, put_u64, take_u64};
use crate::world::World;
use thrust_core::{Error, Result};

#[derive(Default, Debug)]
pub struct Family {
    parent: Option<Entity>,
    first: Option<Entity>,
    last: Option<Entity>,
    previous: Option<Entity>,
    next: Option<Entity>,
}

impl Component for Family {}

impl Family {
    pub(crate) fn encode(&self, out: &mut Vec<u8>) {
        for link in [self.parent, self.first, self.last, self.previous, self.next] {
            put_u64(out, link.map_or(0, Entity::to_bits));
        }
    }

    pub(crate) fn decode(input: &mut &[u8]) -> Result<Self> {
        let mut link = || take_u64(input).map(Entity::from_bits);
        Ok(Self {
            parent: link()?,
            first: link()?,
            last: link()?,
            previous: link()?,
            next: link()?,
        })
    }
}

impl Family {
    pub fn parent(&self) -> Option<Entity> {
        self.parent
    }

    pub fn first_child(&self) -> Option<Entity> {
        self.first
    }

    pub fn next_sibling(&self) -> Option<Entity> {
        self.next
    }
}

#[derive(Clone, Copy)]
enum Mark {
    New,
    Open,
    Done,
}

pub struct Children<'w> {
    world: &'w World,
    next: Option<Entity>,
}

impl Iterator for Children<'_> {
    type Item = Entity;

    fn next(&mut self) -> Option<Entity> {
        let child = self.next?;
        self.next = self.world.get::<Family>(child)?.next;
        Some(child)
    }
}

impl World {
    pub fn parent(&self, entity: Entity) -> Option<Entity> {
        self.get::<Family>(entity)?.parent
    }

    pub fn children(&self, entity: Entity) -> Children<'_> {
        Children {
            world: self,
            next: self.get::<Family>(entity).and_then(|family| family.first),
        }
    }

    pub fn set_parent(&mut self, child: Entity, parent: Option<Entity>) -> Result<()> {
        let mut ancestor = parent;
        while let Some(entity) = ancestor {
            if entity == child {
                return Err(Error::new(
                    "ecs.family_cycle",
                    format_args!("{child:?} cannot become its own descendant"),
                ));
            }
            ancestor = self.parent(entity);
        }
        for entity in [Some(child), parent].into_iter().flatten() {
            if self.get::<Family>(entity).is_none() {
                self.insert(entity, Family::default())?;
            }
        }
        self.unlink(child);
        let Some(parent) = parent else {
            return Ok(());
        };
        let previous = self.get::<Family>(parent).and_then(|family| family.last);
        self.link(parent, |family| {
            family.first = family.first.or(Some(child));
            family.last = Some(child);
        });
        self.link(child, |family| {
            family.parent = Some(parent);
            family.previous = previous;
        });
        if let Some(previous) = previous {
            self.link(previous, |family| family.next = Some(child));
        }
        Ok(())
    }

    pub(crate) fn check_families(&self) -> Result<()> {
        let has_family = |entity: &Entity| self.get::<Family>(*entity).is_some();
        let members: Vec<_> = self.entities().filter(has_family).collect();
        self.check_way(&members, |family| [family.parent, None])?;
        self.check_way(&members, |family| [family.first, family.next])
    }

    fn check_way(&self, members: &[Entity], way: impl Fn(&Family) -> [Option<Entity>; 2]) -> Result<()> {
        let count = members.iter().map(|entity| entity.index() as usize + 1).max();
        let mut marks = vec![Mark::New; count.unwrap_or(0)];
        let mut open = Vec::new();
        for member in members {
            open.push((*member, false));
            while let Some((entity, done)) = open.pop() {
                let mark = &mut marks[entity.index() as usize];
                if done {
                    *mark = Mark::Done;
                    continue;
                }
                match mark {
                    Mark::Done => continue,
                    Mark::Open => return Err(corrupt("a family is its own ancestor")),
                    Mark::New => *mark = Mark::Open,
                }
                open.push((entity, true));
                let next = self
                    .get::<Family>(entity)
                    .map(&way)
                    .into_iter()
                    .flatten()
                    .flatten();
                open.extend(
                    next.filter(|next| self.get::<Family>(*next).is_some())
                        .map(|next| (next, false)),
                );
            }
        }
        Ok(())
    }

    fn link(&mut self, entity: Entity, change: impl FnOnce(&mut Family)) {
        if let Some(mut family) = self.get_mut::<Family>(entity) {
            change(&mut family);
        }
    }

    pub(crate) fn unlink(&mut self, child: Entity) {
        let Some(mut family) = self.get_mut::<Family>(child) else {
            return;
        };
        let Some(parent) = family.parent.take() else {
            return;
        };
        let (previous, next) = (family.previous.take(), family.next.take());
        match previous {
            Some(previous) => self.link(previous, |family| family.next = next),
            None => self.link(parent, |family| family.first = next),
        }
        match next {
            Some(next) => self.link(next, |family| family.previous = previous),
            None => self.link(parent, |family| family.last = previous),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Codecs;

    fn three() -> (World, [Entity; 3]) {
        let mut world = World::default();
        let family = [(); 3].map(|()| world.spawn(Family::default()).unwrap());
        world.set_parent(family[1], Some(family[0])).unwrap();
        world.set_parent(family[2], Some(family[0])).unwrap();
        (world, family)
    }

    fn reload(world: &World) -> Result<World> {
        let codecs = Codecs::default();
        let mut loaded = World::default();
        loaded.load(&codecs, &world.save(&codecs)?)?;
        Ok(loaded)
    }

    #[test]
    fn families_without_a_loop_are_loaded() {
        let (mut world, [top, first, second]) = three();
        world.set_parent(top, None).unwrap();
        assert!(reload(&world).unwrap().children(top).eq([first, second]));
        world.remove::<Family>(first).unwrap();
        assert!(reload(&world).is_ok());
    }

    #[test]
    fn loops_in_loaded_families_are_refused() {
        type Damage = fn(&mut World, [Entity; 3]);
        let damages: [Damage; 4] = [
            |world, [top, first, _]| world.link(top, |family| family.parent = Some(first)),
            |world, [_, first, second]| world.link(second, |family| family.next = Some(first)),
            |world, [top, first, _]| world.link(first, |family| family.first = Some(top)),
            |world, [top, ..]| world.link(top, |family| family.parent = Some(top)),
        ];
        for damage in damages {
            let (mut world, family) = three();
            damage(&mut world, family);
            let error = reload(&world).err().unwrap();
            assert!(error.message.contains("its own ancestor"), "{error}");
        }
    }
}
