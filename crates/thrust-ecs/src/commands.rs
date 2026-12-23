use crate::bundle::Bundle;
use crate::entity::Entity;
use crate::resource::Resource;
use crate::world::World;
use std::mem::MaybeUninit;
use thrust_core::{Error, Result};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct NewEntity {
    index: u32,
    tick: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    Existing(Entity),
    New(NewEntity),
}

impl From<Entity> for Target {
    fn from(entity: Entity) -> Self {
        Self::Existing(entity)
    }
}

impl From<NewEntity> for Target {
    fn from(entity: NewEntity) -> Self {
        Self::New(entity)
    }
}

struct Applier<'a> {
    world: &'a mut World,
    spawned: &'a mut Vec<Option<Entity>>,
    tick: u64,
}

impl Applier<'_> {
    fn find(&self, target: Target) -> Result<Option<Entity>> {
        match target {
            Target::Existing(entity) => Ok(self.world.contains(entity).then_some(entity)),
            Target::New(new) if new.tick == self.tick => {
                let entity = self.spawned.get(new.index as usize).copied().flatten();
                Ok(entity.filter(|&entity| self.world.contains(entity)))
            }
            Target::New(_) => Err(Error::new(
                "ecs.foreign_command",
                "a new entity is only known to the commands of the run that made it",
            )),
        }
    }
}

type Invoke = unsafe fn(*const u8, Option<&mut Applier<'_>>) -> Result<()>;

#[derive(Clone, Copy)]
struct Record {
    invoke: Invoke,
    bytes: usize,
}

#[derive(Default)]
pub struct CommandBuffer {
    bytes: Vec<MaybeUninit<u8>>,
    done: usize,
    spawned: Vec<Option<Entity>>,
    spawns: u32,
    tick: u64,
}

unsafe fn invoke<C: FnOnce(&mut Applier<'_>) -> Result<()>>(
    payload: *const u8,
    applier: Option<&mut Applier<'_>>,
) -> Result<()> {
    let command = unsafe { payload.cast::<C>().read_unaligned() };
    applier.map_or(Ok(()), command)
}

impl CommandBuffer {
    fn push<C: FnOnce(&mut Applier<'_>) -> Result<()> + Send + 'static>(&mut self, command: C) {
        let bytes = size_of::<Record>() + size_of::<C>();
        self.bytes.reserve(bytes);
        let start = self.bytes.len();
        let record = Record {
            invoke: invoke::<C>,
            bytes,
        };
        unsafe {
            let target = self.bytes.as_mut_ptr().add(start).cast::<u8>();
            target.cast::<Record>().write_unaligned(record);
            target
                .add(size_of::<Record>())
                .cast::<C>()
                .write_unaligned(command);
            self.bytes.set_len(start + bytes);
        }
    }

    fn take_next(&mut self) -> Option<(Invoke, *const u8)> {
        if self.done >= self.bytes.len() {
            return None;
        }
        unsafe {
            let start = self.bytes.as_ptr().add(self.done).cast::<u8>();
            let record = start.cast::<Record>().read_unaligned();
            self.done += record.bytes;
            Some((record.invoke, start.add(size_of::<Record>())))
        }
    }

    pub(crate) fn start(&mut self, tick: u64) -> Commands<'_> {
        self.tick = tick;
        Commands { buffer: self }
    }

    pub(crate) fn apply(&mut self, world: &mut World) -> Result<()> {
        let mut outcome = Ok(());
        let mut spawned = std::mem::take(&mut self.spawned);
        while let Some((invoke, payload)) = self.take_next() {
            let mut applier = Applier {
                world,
                spawned: &mut spawned,
                tick: self.tick,
            };
            let result = unsafe { invoke(payload, Some(&mut applier)) };
            outcome = outcome.and(result);
        }
        spawned.clear();
        self.spawned = spawned;
        self.reset();
        outcome
    }

    fn reset(&mut self) {
        self.bytes.clear();
        self.done = 0;
        self.spawns = 0;
    }
}

impl Drop for CommandBuffer {
    fn drop(&mut self) {
        while let Some((invoke, payload)) = self.take_next() {
            let _ = unsafe { invoke(payload, None) };
        }
    }
}

pub struct Commands<'w> {
    buffer: &'w mut CommandBuffer,
}

impl Commands<'_> {
    pub fn spawn<B: Bundle>(&mut self, bundle: B) -> NewEntity {
        let entity = NewEntity {
            index: self.buffer.spawns,
            tick: self.buffer.tick,
        };
        self.buffer.spawns += 1;
        self.buffer.push(move |applier| {
            let result = applier.world.spawn(bundle);
            applier.spawned.push(result.as_ref().ok().copied());
            result.map(|_| ())
        });
        entity
    }

    pub fn insert<B: Bundle>(&mut self, target: impl Into<Target>, bundle: B) {
        let target = target.into();
        self.buffer.push(move |applier| match applier.find(target)? {
            Some(entity) => applier.world.insert(entity, bundle),
            None => Ok(()),
        });
    }

    pub fn remove<B: Bundle>(&mut self, target: impl Into<Target>) {
        let target = target.into();
        self.buffer.push(move |applier| match applier.find(target)? {
            Some(entity) => applier.world.remove::<B>(entity),
            None => Ok(()),
        });
    }

    pub fn despawn(&mut self, target: impl Into<Target>) {
        let target = target.into();
        self.buffer.push(move |applier| {
            if let Some(entity) = applier.find(target)? {
                applier.world.despawn(entity);
            }
            Ok(())
        });
    }

    pub fn set_parent(&mut self, child: impl Into<Target>, parent: Option<Target>) {
        let child = child.into();
        self.buffer.push(move |applier| {
            let Some(child) = applier.find(child)? else {
                return Ok(());
            };
            let parent = match parent {
                Some(parent) => match applier.find(parent)? {
                    Some(parent) => Some(parent),
                    None => return Ok(()),
                },
                None => None,
            };
            applier.world.set_parent(child, parent)
        });
    }

    pub fn insert_resource<T: Resource>(&mut self, value: T) {
        self.run(move |world| {
            world.insert_resource(value);
            Ok(())
        });
    }

    pub fn run(&mut self, command: impl FnOnce(&mut World) -> Result<()> + Send + 'static) {
        self.buffer.push(move |applier| command(applier.world));
    }
}
