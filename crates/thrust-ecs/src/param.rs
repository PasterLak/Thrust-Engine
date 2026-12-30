use crate::access::SystemAccess;
use crate::commands::{CommandBuffer, Commands};
use crate::query::{Query, QueryData, QueryFilter, QueryState};
use crate::resource::{Res, ResMut, Resource};
use crate::world::World;
use std::any::type_name;
use std::marker::PhantomData;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::Ordering;
use thrust_core::{Error, Fnv, Random, Result};
use thrust_jobs::Jobs;

#[derive(Clone, Copy)]
pub struct RunContext<'w> {
    pub(crate) world: &'w World,
    pub(crate) jobs: &'w Jobs,
    pub(crate) tick: u64,
    pub(crate) last_run: u64,
}

#[doc(hidden)]
pub unsafe trait SystemParam {
    type State: Send + 'static;
    type Item<'w>;

    fn init(world: &mut World, access: &mut SystemAccess, seed: u64) -> Result<Self::State>;
    unsafe fn fetch<'w>(state: &'w mut Self::State, context: RunContext<'w>) -> Result<Self::Item<'w>>;

    fn apply(_: &mut Self::State, _: &mut World) -> Result<()> {
        Ok(())
    }
}

fn alias(name: &str) -> Error {
    Error::new(
        "ecs.system_alias",
        format_args!("one system borrows {name} twice"),
    )
}

unsafe impl<D: QueryData + 'static, F: QueryFilter + 'static> SystemParam for Query<'_, D, F> {
    type State = QueryState<D, F>;
    type Item<'w> = Query<'w, D, F>;

    fn init(world: &mut World, access: &mut SystemAccess, _: u64) -> Result<Self::State> {
        let state = QueryState::new(world)?;
        if let Some(id) = access
            .queries
            .iter()
            .find_map(|other| other.conflict(&state.access))
        {
            return Err(alias(world.components[id as usize].name));
        }
        access.queries.push(state.access.clone());
        Ok(state)
    }

    unsafe fn fetch<'w>(state: &'w mut Self::State, context: RunContext<'w>) -> Result<Self::Item<'w>> {
        state.refresh(context.world)?;
        Ok(Query {
            world: context.world,
            state,
            jobs: Some(context.jobs),
            tick: context.tick,
            last_run: context.last_run,
        })
    }
}

#[doc(hidden)]
pub struct ResourceState<T> {
    id: u32,
    resource: PhantomData<fn() -> T>,
}

fn missing<T>() -> Error {
    Error::new(
        "ecs.missing_resource",
        format_args!("the world has no {}", type_name::<T>()),
    )
}

unsafe impl<T: Resource> SystemParam for Res<'_, T> {
    type State = ResourceState<T>;
    type Item<'w> = Res<'w, T>;

    fn init(world: &mut World, access: &mut SystemAccess, _: u64) -> Result<Self::State> {
        let id = world.resource_id::<T>();
        if access.resource_writes.contains(id) {
            return Err(alias(type_name::<T>()));
        }
        access.resource_reads.insert(id);
        Ok(ResourceState {
            id,
            resource: PhantomData,
        })
    }

    unsafe fn fetch<'w>(state: &'w mut Self::State, context: RunContext<'w>) -> Result<Res<'w, T>> {
        let cell = context.world.resources[state.id as usize]
            .as_ref()
            .ok_or_else(missing::<T>)?;
        Ok(Res {
            value: unsafe { cell.value.cast::<T>().as_ref() },
            changed: cell.tick.load(Ordering::Relaxed) > context.last_run,
        })
    }
}

unsafe impl<T: Resource> SystemParam for ResMut<'_, T> {
    type State = ResourceState<T>;
    type Item<'w> = ResMut<'w, T>;

    fn init(world: &mut World, access: &mut SystemAccess, _: u64) -> Result<Self::State> {
        let id = world.resource_id::<T>();
        if access.resource_writes.contains(id) || access.resource_reads.contains(id) {
            return Err(alias(type_name::<T>()));
        }
        access.resource_writes.insert(id);
        Ok(ResourceState {
            id,
            resource: PhantomData,
        })
    }

    unsafe fn fetch<'w>(state: &'w mut Self::State, context: RunContext<'w>) -> Result<ResMut<'w, T>> {
        let cell = context.world.resources[state.id as usize]
            .as_ref()
            .ok_or_else(missing::<T>)?;
        Ok(ResMut {
            value: unsafe { cell.value.cast::<T>().as_mut() },
            slot: &cell.tick,
            tick: context.tick,
            changed: cell.tick.load(Ordering::Relaxed) > context.last_run,
        })
    }
}

unsafe impl SystemParam for Commands<'_> {
    type State = CommandBuffer;
    type Item<'w> = Commands<'w>;

    fn init(_: &mut World, access: &mut SystemAccess, _: u64) -> Result<CommandBuffer> {
        access.commands = true;
        Ok(CommandBuffer::default())
    }

    unsafe fn fetch<'w>(state: &'w mut CommandBuffer, context: RunContext<'w>) -> Result<Commands<'w>> {
        Ok(state.start(context.tick))
    }

    fn apply(state: &mut CommandBuffer, world: &mut World) -> Result<()> {
        state.apply(world)
    }
}

unsafe impl SystemParam for &Jobs {
    type State = ();
    type Item<'w> = &'w Jobs;

    fn init(_: &mut World, _: &mut SystemAccess, _: u64) -> Result<()> {
        Ok(())
    }

    unsafe fn fetch<'w>(_: &'w mut (), context: RunContext<'w>) -> Result<&'w Jobs> {
        Ok(context.jobs)
    }
}

pub struct Local<'w, T>(&'w mut T);

impl<T> Deref for Local<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        self.0
    }
}

impl<T> DerefMut for Local<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        self.0
    }
}

unsafe impl<T: Default + Send + 'static> SystemParam for Local<'_, T> {
    type State = T;
    type Item<'w> = Local<'w, T>;

    fn init(_: &mut World, _: &mut SystemAccess, _: u64) -> Result<T> {
        Ok(T::default())
    }

    unsafe fn fetch<'w>(state: &'w mut T, _: RunContext<'w>) -> Result<Local<'w, T>> {
        Ok(Local(state))
    }
}

pub struct RandomStream<'w>(&'w mut Random);

impl Deref for RandomStream<'_> {
    type Target = Random;

    fn deref(&self) -> &Random {
        self.0
    }
}

impl DerefMut for RandomStream<'_> {
    fn deref_mut(&mut self) -> &mut Random {
        self.0
    }
}

unsafe impl SystemParam for RandomStream<'_> {
    type State = (u64, Random);
    type Item<'w> = RandomStream<'w>;

    fn init(_: &mut World, access: &mut SystemAccess, seed: u64) -> Result<(u64, Random)> {
        let seed = match access.streams {
            0 => seed,
            stream => {
                let hash = Fnv::default().write(&seed.to_le_bytes());
                hash.write(&stream.to_le_bytes()).finish()
            }
        };
        access.streams += 1;
        Ok((seed, Random::new(seed)))
    }

    unsafe fn fetch<'w>(
        (seed, random): &'w mut (u64, Random),
        context: RunContext<'w>,
    ) -> Result<RandomStream<'w>> {
        let hash = Fnv::default().write(&seed.to_le_bytes());
        *random = Random::new(hash.write(&context.world.runs.to_le_bytes()).finish());
        Ok(RandomStream(random))
    }
}

macro_rules! tuple_param {
    ($($name:ident),*) => {
        #[allow(non_snake_case, unused_variables, clippy::unused_unit)]
        unsafe impl<$($name: SystemParam),*> SystemParam for ($($name,)*) {
            type State = ($($name::State,)*);
            type Item<'w> = ($($name::Item<'w>,)*);

            fn init(world: &mut World, access: &mut SystemAccess, seed: u64) -> Result<Self::State> {
                Ok(($($name::init(world, access, seed)?,)*))
            }

            unsafe fn fetch<'w>(state: &'w mut Self::State, context: RunContext<'w>) -> Result<Self::Item<'w>> {
                let ($($name,)*) = state;
                Ok(($(unsafe { $name::fetch($name, context) }?,)*))
            }

            fn apply(state: &mut Self::State, world: &mut World) -> Result<()> {
                let ($($name,)*) = state;
                let outcome = Ok(());
                $(let outcome = outcome.and($name::apply($name, world));)*
                outcome
            }
        }
    };
}

tuple_param!();
tuple_param!(A);
tuple_param!(A, B);
tuple_param!(A, B, C);
tuple_param!(A, B, C, D);
tuple_param!(A, B, C, D, E);
tuple_param!(A, B, C, D, E, F);
tuple_param!(A, B, C, D, E, F, G);
tuple_param!(A, B, C, D, E, F, G, H);
