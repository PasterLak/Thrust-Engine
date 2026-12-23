use super::data::QueryData;
use super::filter::QueryFilter;
use super::view::Query;
use crate::access::QueryAccess;
use crate::component::{ComponentId, IdSet, Storage};
use crate::world::World;
use thrust_core::{Error, Result};
use thrust_jobs::Jobs;

pub struct QueryState<D: QueryData, F: QueryFilter = ()> {
    pub(crate) data: D::State,
    pub(crate) filter: F::State,
    pub(crate) access: QueryAccess,
    pub(crate) matched: Vec<u32>,
    pub(crate) members: IdSet,
    pub(crate) drivers: Vec<ComponentId>,
    required: Vec<u32>,
    excluded: Vec<u32>,
    world: u64,
    seen: usize,
    last_run: u64,
}

impl<D: QueryData, F: QueryFilter> QueryState<D, F> {
    pub fn new(world: &mut World) -> Result<Self> {
        let data = D::resolve(world);
        let filter = F::resolve(world);
        let mut access = QueryAccess::default();
        D::describe(&data, &mut access);
        if let Some(id) = access.alias {
            return Err(Error::new(
                "ecs.query_alias",
                format_args!("one query borrows {} twice", world.components[id.0 as usize].name),
            ));
        }
        F::describe(&filter, &mut access);
        let stored = |id: &u32, storage| world.components[*id as usize].storage == storage;
        let mut state = Self {
            required: access
                .with
                .iter()
                .filter(|id| stored(id, Storage::Table))
                .collect(),
            excluded: access
                .without
                .iter()
                .filter(|id| stored(id, Storage::Table))
                .collect(),
            drivers: access
                .with
                .iter()
                .filter(|id| stored(id, Storage::Sparse))
                .map(ComponentId)
                .collect(),
            data,
            filter,
            access,
            matched: Vec::new(),
            members: IdSet::default(),
            world: world.id,
            seen: 0,
            last_run: 0,
        };
        state.refresh(world)?;
        Ok(state)
    }

    pub(crate) fn refresh(&mut self, world: &World) -> Result<()> {
        if world.id != self.world {
            return Err(Error::new(
                "ecs.other_world",
                "the query belongs to another world",
            ));
        }
        for (id, archetype) in world.archetypes.iter().enumerate().skip(self.seen) {
            let has = |id: &u32| archetype.members.contains(*id);
            if self.required.iter().all(has) && !self.excluded.iter().any(has) {
                self.matched.push(id as u32);
                self.members.insert(id as u32);
            }
        }
        self.seen = world.archetypes.len();
        Ok(())
    }

    pub fn on<'w>(&'w mut self, world: &'w mut World) -> Result<Query<'w, D, F>> {
        self.start(world, None)
    }

    pub fn on_jobs<'w>(&'w mut self, world: &'w mut World, jobs: &'w Jobs) -> Result<Query<'w, D, F>> {
        self.start(world, Some(jobs))
    }

    fn start<'w>(&'w mut self, world: &'w mut World, jobs: Option<&'w Jobs>) -> Result<Query<'w, D, F>> {
        self.refresh(world)?;
        let tick = world.tick;
        world.tick += 1;
        let last_run = std::mem::replace(&mut self.last_run, tick);
        Ok(Query {
            world,
            state: self,
            jobs,
            tick,
            last_run,
        })
    }
}
