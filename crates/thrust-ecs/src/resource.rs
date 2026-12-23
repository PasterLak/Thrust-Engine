use crate::component::{DropValue, drop_of};
use std::alloc::{Layout, dealloc};
use std::ops::{Deref, DerefMut};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU64, Ordering};
use thrust_core::EventLog;

pub trait Resource: Send + Sync + 'static {}

impl Resource for EventLog {}

pub(crate) struct ResourceCell {
    pub value: NonNull<u8>,
    pub tick: AtomicU64,
    drop: Option<DropValue>,
    layout: Layout,
}

impl ResourceCell {
    pub fn new<T: Resource>(value: T, tick: u64) -> Self {
        Self {
            value: NonNull::from(Box::leak(Box::new(value))).cast(),
            tick: AtomicU64::new(tick),
            drop: drop_of::<T>(),
            layout: Layout::new::<T>(),
        }
    }

    pub unsafe fn take<T: Resource>(self) -> T {
        let value = self.value.cast::<T>();
        std::mem::forget(self);
        unsafe { *Box::from_raw(value.as_ptr()) }
    }
}

impl Drop for ResourceCell {
    fn drop(&mut self) {
        unsafe {
            if let Some(drop) = self.drop {
                drop(self.value.as_ptr());
            }
            if self.layout.size() > 0 {
                dealloc(self.value.as_ptr(), self.layout);
            }
        }
    }
}

pub struct Res<'w, T> {
    pub(crate) value: &'w T,
    pub(crate) changed: bool,
}

impl<T> Res<'_, T> {
    pub fn is_changed(&self) -> bool {
        self.changed
    }
}

impl<T> Deref for Res<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        self.value
    }
}

pub struct ResMut<'w, T> {
    pub(crate) value: &'w mut T,
    pub(crate) slot: &'w AtomicU64,
    pub(crate) tick: u64,
    pub(crate) changed: bool,
}

impl<T> ResMut<'_, T> {
    pub fn is_changed(&self) -> bool {
        self.changed
    }
}

impl<T> Deref for ResMut<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        self.value
    }
}

impl<T> DerefMut for ResMut<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        self.slot.store(self.tick, Ordering::Relaxed);
        self.value
    }
}
