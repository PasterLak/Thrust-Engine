use crate::component::Component;
use crate::entity::Entity;
use crate::wire::{put_u64, take_u64};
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
