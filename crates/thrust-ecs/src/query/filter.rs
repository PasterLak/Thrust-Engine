use super::cells::{Cells, ChunkView};
use crate::access::QueryAccess;
use crate::component::{Component, ComponentId, Storage};
use crate::world::World;
use std::marker::PhantomData;
use std::sync::atomic::Ordering;

#[doc(hidden)]
pub unsafe trait QueryFilter {
    type State: Send + Sync + 'static;
    type Fetch<'w>: Copy;
    const WHOLE_CHUNKS: bool;

    fn resolve(world: &mut World) -> Self::State;
    fn describe(state: &Self::State, access: &mut QueryAccess);
    unsafe fn open<'w>(state: &Self::State, view: ChunkView<'w>) -> Option<Self::Fetch<'w>>;
    unsafe fn accepts(fetch: Self::Fetch<'_>, row: usize) -> bool;
}

pub struct With<T>(PhantomData<T>);
pub struct Without<T>(PhantomData<T>);
pub struct Changed<T>(PhantomData<T>);

unsafe impl<T: Component> QueryFilter for With<T> {
    type State = ComponentId;
    type Fetch<'w> = Option<Cells<'w, T>>;
    const WHOLE_CHUNKS: bool = matches!(T::STORAGE, Storage::Table);

    fn resolve(world: &mut World) -> ComponentId {
        world.component::<T>()
    }

    fn describe(id: &ComponentId, access: &mut QueryAccess) {
        access.with.insert(id.0);
    }

    unsafe fn open<'w>(id: &ComponentId, view: ChunkView<'w>) -> Option<Self::Fetch<'w>> {
        Some(if Self::WHOLE_CHUNKS {
            None
        } else {
            unsafe { Cells::open(view, *id) }
        })
    }

    #[inline(always)]
    unsafe fn accepts(cells: Self::Fetch<'_>, row: usize) -> bool {
        cells.is_none_or(|cells| unsafe { cells.slot(row) }.is_some())
    }
}

unsafe impl<T: Component> QueryFilter for Without<T> {
    type State = ComponentId;
    type Fetch<'w> = Option<Cells<'w, T>>;
    const WHOLE_CHUNKS: bool = With::<T>::WHOLE_CHUNKS;

    fn resolve(world: &mut World) -> ComponentId {
        world.component::<T>()
    }

    fn describe(id: &ComponentId, access: &mut QueryAccess) {
        access.without.insert(id.0);
    }

    unsafe fn open<'w>(id: &ComponentId, view: ChunkView<'w>) -> Option<Self::Fetch<'w>> {
        unsafe { With::<T>::open(id, view) }
    }

    #[inline(always)]
    unsafe fn accepts(cells: Self::Fetch<'_>, row: usize) -> bool {
        cells.is_none_or(|cells| unsafe { cells.slot(row) }.is_none())
    }
}

unsafe impl<T: Component> QueryFilter for Changed<T> {
    type State = ComponentId;
    type Fetch<'w> = (Cells<'w, T>, u64);
    const WHOLE_CHUNKS: bool = matches!(T::STORAGE, Storage::Table) && !T::TRACK_EACH;

    fn resolve(world: &mut World) -> ComponentId {
        world.component::<T>()
    }

    fn describe(id: &ComponentId, access: &mut QueryAccess) {
        access.reads.insert(id.0);
        access.with.insert(id.0);
    }

    unsafe fn open<'w>(id: &ComponentId, view: ChunkView<'w>) -> Option<Self::Fetch<'w>> {
        let cells = unsafe { Cells::open(view, *id) }?;
        (cells.block.load(Ordering::Relaxed) > view.last_run).then_some((cells, view.last_run))
    }

    #[inline(always)]
    unsafe fn accepts((cells, last_run): Self::Fetch<'_>, row: usize) -> bool {
        unsafe {
            cells.slot(row).is_some_and(|slot| {
                cells
                    .row_tick(slot)
                    .is_none_or(|tick| tick.load(Ordering::Relaxed) > last_run)
            })
        }
    }
}

macro_rules! tuple_filter {
    ($($name:ident),*) => {
        #[allow(non_snake_case, unused_variables)]
        unsafe impl<$($name: QueryFilter),*> QueryFilter for ($($name,)*) {
            type State = ($($name::State,)*);
            type Fetch<'w> = ($($name::Fetch<'w>,)*);
            const WHOLE_CHUNKS: bool = true $(&& $name::WHOLE_CHUNKS)*;

            #[allow(clippy::unused_unit)]
            fn resolve(world: &mut World) -> Self::State {
                ($($name::resolve(world),)*)
            }

            fn describe(($($name,)*): &Self::State, access: &mut QueryAccess) {
                $($name::describe($name, access);)*
            }

            unsafe fn open<'w>(($($name,)*): &Self::State, view: ChunkView<'w>) -> Option<Self::Fetch<'w>> {
                Some(($(unsafe { $name::open($name, view) }?,)*))
            }

            #[inline(always)]
            unsafe fn accepts(($($name,)*): Self::Fetch<'_>, row: usize) -> bool {
                true $(&& unsafe { $name::accepts($name, row) })*
            }
        }
    };
}

tuple_filter!();
tuple_filter!(A);
tuple_filter!(A, B);
tuple_filter!(A, B, C);
tuple_filter!(A, B, C, D);
