use super::data::QueryData;
use crate::component::{Component, Storage};
use std::ops::Range;
use std::slice::{from_raw_parts, from_raw_parts_mut};
use std::sync::atomic::Ordering;

#[doc(hidden)]
pub unsafe trait SliceQuery: QueryData {
    type Slices<'w>;

    unsafe fn slices<'w>(fetch: Self::Fetch<'w>, rows: Range<usize>) -> Self::Slices<'w>;
}

const fn assert_table<T: Component>() {
    assert!(
        matches!(T::STORAGE, Storage::Table),
        "sparse components have no slices"
    );
}

unsafe impl<T: Component> SliceQuery for &T {
    type Slices<'w> = &'w [T];

    unsafe fn slices<'w>(cells: Self::Fetch<'w>, rows: Range<usize>) -> &'w [T] {
        const { assert_table::<T>() };
        unsafe { from_raw_parts(cells.values.add(rows.start), rows.len()) }
    }
}

unsafe impl<T: Component> SliceQuery for &mut T {
    type Slices<'w> = &'w mut [T];

    unsafe fn slices<'w>(cells: Self::Fetch<'w>, rows: Range<usize>) -> &'w mut [T] {
        const { assert_table::<T>() };
        unsafe {
            if T::TRACK_EACH {
                for tick in rows.clone().filter_map(|row| cells.row_tick(row)) {
                    tick.store(cells.tick, Ordering::Relaxed);
                }
            }
            from_raw_parts_mut(cells.values.add(rows.start), rows.len())
        }
    }
}

macro_rules! tuple_slices {
    ($($name:ident),+) => {
        #[allow(non_snake_case)]
        unsafe impl<$($name: SliceQuery),+> SliceQuery for ($($name,)+) {
            type Slices<'w> = ($($name::Slices<'w>,)+);

            unsafe fn slices<'w>(($($name,)+): Self::Fetch<'w>, rows: Range<usize>) -> Self::Slices<'w> {
                ($(unsafe { $name::slices($name, rows.clone()) },)+)
            }
        }
    };
}

tuple_slices!(A);
tuple_slices!(A, B);
tuple_slices!(A, B, C);
tuple_slices!(A, B, C, D);
tuple_slices!(A, B, C, D, E);
tuple_slices!(A, B, C, D, E, F);
