use super::cells::ChunkView;
use super::data::{QueryData, ReadOnlyQuery};
use super::filter::QueryFilter;
use super::slices::SliceQuery;
use super::spans::Spans;
use super::state::QueryState;
use crate::entity::Entity;
use crate::sparse::SparseSet;
use crate::world::World;
use std::ops::Range;
use thrust_jobs::Jobs;

const MIN_GRAIN: usize = 1024;
const TASKS_PER_WORKER: usize = 4;

pub struct Query<'w, D: QueryData, F: QueryFilter = ()> {
    pub(crate) world: &'w World,
    pub(crate) state: &'w QueryState<D, F>,
    pub(crate) jobs: Option<&'w Jobs>,
    pub(crate) tick: u64,
    pub(crate) last_run: u64,
}

impl<D: QueryData, F: QueryFilter> Query<'_, D, F> {
    fn driver(&self) -> Option<&SparseSet> {
        self.state
            .drivers
            .iter()
            .filter_map(|id| self.world.sparse[id.0 as usize].as_ref())
            .min_by_key(|set| set.entities().len())
    }

    fn candidates(&self) -> usize {
        self.driver().map_or_else(
            || {
                let archetypes = &self.world.archetypes;
                self.state
                    .matched
                    .iter()
                    .map(|&id| archetypes[id as usize].len)
                    .sum()
            },
            |set| set.entities().len(),
        )
    }

    fn spans(&self, range: Range<usize>) -> Spans<'_> {
        Spans {
            world: self.world,
            matched: &self.state.matched,
            members: &self.state.members,
            driver: self.driver(),
            tick: self.tick,
            last_run: self.last_run,
            next: range.start,
            remaining: range.len(),
        }
    }

    #[inline]
    unsafe fn visit<'a>(&'a self, range: Range<usize>, work: &mut impl FnMut(D::Item<'a>)) {
        for (view, rows) in self.spans(range) {
            unsafe {
                let Some(filter) = F::open(&self.state.filter, view) else {
                    continue;
                };
                let Some(data) = D::open(&self.state.data, view) else {
                    continue;
                };
                for row in rows {
                    if (F::WHOLE_CHUNKS || F::accepts(filter, row))
                        && let Some(item) = D::row(data, row)
                    {
                        work(item);
                    }
                }
            }
        }
    }

    unsafe fn visit_slices<'a>(&'a self, range: Range<usize>, work: &mut impl FnMut(D::Slices<'a>))
    where
        D: SliceQuery,
    {
        const {
            assert!(F::WHOLE_CHUNKS, "slices need filters that accept whole chunks");
        }
        for (view, rows) in self.spans(range) {
            unsafe {
                if F::open(&self.state.filter, view).is_some()
                    && let Some(data) = D::open(&self.state.data, view)
                {
                    work(D::slices(data, rows));
                }
            }
        }
    }

    fn split(&self, grain: Option<usize>, work: impl Fn(Range<usize>) + Sync) {
        let count = self.candidates();
        let Some(jobs) = self.jobs else {
            work(0..count);
            return;
        };
        let share = count / (jobs.workers() * TASKS_PER_WORKER);
        jobs.for_each_range(count, grain.unwrap_or(share.max(MIN_GRAIN)), work);
    }

    #[inline]
    pub fn each<'a>(&'a mut self, mut work: impl FnMut(D::Item<'a>)) {
        unsafe { self.visit(0..self.candidates(), &mut work) };
    }

    pub fn each_slice<'a>(&'a mut self, mut work: impl FnMut(D::Slices<'a>))
    where
        D: SliceQuery,
    {
        unsafe { self.visit_slices(0..self.candidates(), &mut work) };
    }

    pub fn par_each<'a>(&'a mut self, work: impl Fn(D::Item<'a>) + Sync) {
        let query = &*self;
        query.split(None, |range| unsafe {
            query.visit(range, &mut |item| work(item))
        });
    }

    pub fn par_each_grain<'a>(&'a mut self, grain: usize, work: impl Fn(D::Item<'a>) + Sync) {
        let query = &*self;
        query.split(Some(grain), |range| unsafe {
            query.visit(range, &mut |item| work(item));
        });
    }

    pub fn par_each_slice<'a>(&'a mut self, work: impl Fn(D::Slices<'a>) + Sync)
    where
        D: SliceQuery,
    {
        let query = &*self;
        query.split(None, |range| unsafe {
            query.visit_slices(range, &mut |slices| work(slices));
        });
    }

    unsafe fn lookup(&self, entity: Entity) -> Option<D::Item<'_>> {
        let place = self.world.entities.place(entity)?;
        let chunk = self.world.chunks.get(place.chunk);
        if !self.state.members.contains(chunk.archetype) {
            return None;
        }
        let view = ChunkView {
            world: self.world,
            archetype: &self.world.archetypes[chunk.archetype as usize],
            base: chunk.base.as_ptr(),
            tick: self.tick,
            last_run: self.last_run,
        };
        let row = place.row as usize;
        unsafe {
            if !F::accepts(F::open(&self.state.filter, view)?, row) {
                return None;
            }
            D::row(D::open(&self.state.data, view)?, row)
        }
    }

    unsafe fn walk(&self) -> QueryIter<'_, D, F> {
        QueryIter {
            state: self.state,
            spans: self.spans(0..self.candidates()),
            open: None,
            rows: 0..0,
        }
    }

    pub fn get_mut(&mut self, entity: Entity) -> Option<D::Item<'_>> {
        unsafe { self.lookup(entity) }
    }

    pub fn iter_mut(&mut self) -> QueryIter<'_, D, F> {
        unsafe { self.walk() }
    }

    pub fn get(&self, entity: Entity) -> Option<D::Item<'_>>
    where
        D: ReadOnlyQuery,
    {
        unsafe { self.lookup(entity) }
    }

    pub fn iter(&self) -> QueryIter<'_, D, F>
    where
        D: ReadOnlyQuery,
    {
        unsafe { self.walk() }
    }
}

pub struct QueryIter<'w, D: QueryData, F: QueryFilter> {
    state: &'w QueryState<D, F>,
    spans: Spans<'w>,
    open: Option<(F::Fetch<'w>, D::Fetch<'w>)>,
    rows: Range<usize>,
}

impl<'w, D: QueryData, F: QueryFilter> Iterator for QueryIter<'w, D, F> {
    type Item = D::Item<'w>;

    #[inline]
    fn next(&mut self) -> Option<D::Item<'w>> {
        loop {
            if let Some((filter, data)) = self.open {
                for row in self.rows.by_ref() {
                    if unsafe { F::WHOLE_CHUNKS || F::accepts(filter, row) }
                        && let Some(item) = unsafe { D::row(data, row) }
                    {
                        return Some(item);
                    }
                }
            }
            let (view, rows) = self.spans.next()?;
            self.rows = rows;
            self.open = unsafe {
                match F::open(&self.state.filter, view) {
                    Some(filter) => D::open(&self.state.data, view).map(|data| (filter, data)),
                    None => None,
                }
            };
        }
    }
}
