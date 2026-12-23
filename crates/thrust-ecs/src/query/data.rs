use super::cells::{Cells, ChunkView, Mut};
use crate::access::QueryAccess;
use crate::component::{Component, ComponentId, Storage};
use crate::entity::Entity;
use crate::world::World;
use std::sync::atomic::Ordering;

#[doc(hidden)]
pub unsafe trait QueryData {
    type State: Send + Sync + 'static;
    type Fetch<'w>: Copy;
    type Item<'w>;

    fn resolve(world: &mut World) -> Self::State;
    fn describe(state: &Self::State, access: &mut QueryAccess);
    unsafe fn open<'w>(state: &Self::State, view: ChunkView<'w>) -> Option<Self::Fetch<'w>>;
    unsafe fn row<'w>(fetch: Self::Fetch<'w>, row: usize) -> Option<Self::Item<'w>>;
}

#[doc(hidden)]
pub unsafe trait ReadOnlyQuery: QueryData {}

unsafe impl<T: Component> QueryData for &T {
    type State = ComponentId;
    type Fetch<'w> = Cells<'w, T>;
    type Item<'w> = &'w T;

    fn resolve(world: &mut World) -> ComponentId {
        world.component::<T>()
    }

    fn describe(id: &ComponentId, access: &mut QueryAccess) {
        access.read(*id);
    }

    unsafe fn open<'w>(id: &ComponentId, view: ChunkView<'w>) -> Option<Cells<'w, T>> {
        unsafe { Cells::open(view, *id) }
    }

    #[inline(always)]
    unsafe fn row<'w>(cells: Self::Fetch<'w>, row: usize) -> Option<&'w T> {
        unsafe { cells.slot(row).map(|slot| &*cells.values.add(slot)) }
    }
}

unsafe impl<T: Component> ReadOnlyQuery for &T {}

unsafe impl<T: Component> QueryData for &mut T {
    type State = ComponentId;
    type Fetch<'w> = Cells<'w, T>;
    type Item<'w> = &'w mut T;

    fn resolve(world: &mut World) -> ComponentId {
        world.component::<T>()
    }

    fn describe(id: &ComponentId, access: &mut QueryAccess) {
        access.write(*id);
    }

    unsafe fn open<'w>(id: &ComponentId, view: ChunkView<'w>) -> Option<Cells<'w, T>> {
        let cells = unsafe { Cells::open(view, *id) }?;
        if T::STORAGE == Storage::Table {
            cells.mark_block();
        }
        Some(cells)
    }

    #[inline(always)]
    unsafe fn row<'w>(cells: Self::Fetch<'w>, row: usize) -> Option<&'w mut T> {
        unsafe {
            let slot = cells.slot(row)?;
            if T::STORAGE == Storage::Sparse {
                cells.mark_block();
            }
            if let Some(tick) = cells.row_tick(slot) {
                tick.store(cells.tick, Ordering::Relaxed);
            }
            Some(&mut *cells.values.add(slot))
        }
    }
}

unsafe impl<T: Component> QueryData for Mut<'_, T> {
    type State = ComponentId;
    type Fetch<'w> = Cells<'w, T>;
    type Item<'w> = Mut<'w, T>;

    fn resolve(world: &mut World) -> ComponentId {
        world.component::<T>()
    }

    fn describe(id: &ComponentId, access: &mut QueryAccess) {
        access.write(*id);
    }

    unsafe fn open<'w>(id: &ComponentId, view: ChunkView<'w>) -> Option<Cells<'w, T>> {
        unsafe { Cells::open(view, *id) }
    }

    #[inline(always)]
    unsafe fn row<'w>(cells: Self::Fetch<'w>, row: usize) -> Option<Mut<'w, T>> {
        unsafe {
            let slot = cells.slot(row)?;
            let value = &mut *cells.values.add(slot);
            Some(Mut::new(value, cells.block, cells.row_tick(slot), cells.tick))
        }
    }
}

unsafe impl QueryData for Entity {
    type State = ();
    type Fetch<'w> = (&'w World, *const u32);
    type Item<'w> = Entity;

    fn resolve(_: &mut World) {}

    fn describe(_: &(), _: &mut QueryAccess) {}

    unsafe fn open<'w>(_: &(), view: ChunkView<'w>) -> Option<Self::Fetch<'w>> {
        Some((view.world, unsafe { view.entities() }))
    }

    #[inline(always)]
    unsafe fn row<'w>((world, entities): Self::Fetch<'w>, row: usize) -> Option<Self::Item<'w>> {
        Some(world.entities.handle(unsafe { *entities.add(row) }))
    }
}

unsafe impl ReadOnlyQuery for Entity {}

unsafe impl<D: QueryData> QueryData for Option<D> {
    type State = D::State;
    type Fetch<'w> = Option<D::Fetch<'w>>;
    type Item<'w> = Option<D::Item<'w>>;

    fn resolve(world: &mut World) -> D::State {
        D::resolve(world)
    }

    fn describe(state: &D::State, access: &mut QueryAccess) {
        let required = access.with.clone();
        D::describe(state, access);
        access.with = required;
    }

    unsafe fn open<'w>(state: &D::State, view: ChunkView<'w>) -> Option<Self::Fetch<'w>> {
        Some(unsafe { D::open(state, view) })
    }

    #[inline(always)]
    unsafe fn row<'w>(fetch: Self::Fetch<'w>, row: usize) -> Option<Self::Item<'w>> {
        Some(fetch.and_then(|fetch| unsafe { D::row(fetch, row) }))
    }
}

unsafe impl<D: ReadOnlyQuery> ReadOnlyQuery for Option<D> {}

macro_rules! tuple_data {
    ($($name:ident),+) => {
        #[allow(non_snake_case)]
        unsafe impl<$($name: QueryData),+> QueryData for ($($name,)+) {
            type State = ($($name::State,)+);
            type Fetch<'w> = ($($name::Fetch<'w>,)+);
            type Item<'w> = ($($name::Item<'w>,)+);

            fn resolve(world: &mut World) -> Self::State {
                ($($name::resolve(world),)+)
            }

            fn describe(($($name,)+): &Self::State, access: &mut QueryAccess) {
                $($name::describe($name, access);)+
            }

            unsafe fn open<'w>(($($name,)+): &Self::State, view: ChunkView<'w>) -> Option<Self::Fetch<'w>> {
                Some(($(unsafe { $name::open($name, view) }?,)+))
            }

            #[inline(always)]
            unsafe fn row<'w>(($($name,)+): Self::Fetch<'w>, row: usize) -> Option<Self::Item<'w>> {
                Some(($(unsafe { $name::row($name, row) }?,)+))
            }
        }

        unsafe impl<$($name: ReadOnlyQuery),+> ReadOnlyQuery for ($($name,)+) {}
    };
}

tuple_data!(A);
tuple_data!(A, B);
tuple_data!(A, B, C);
tuple_data!(A, B, C, D);
tuple_data!(A, B, C, D, E);
tuple_data!(A, B, C, D, E, G);
tuple_data!(A, B, C, D, E, G, H);
tuple_data!(A, B, C, D, E, G, H, I);
