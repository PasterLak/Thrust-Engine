#![allow(unsafe_code, clippy::unwrap_used)]

mod support;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use support::{FRAME, RATE, SECONDS, at, clip, hall, tone};
use thrust_audio::{Limits, Material, Opening, Source, Space};
use thrust_core::math::{Quat, Vec3};

struct Counting;

static CALLS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        CALLS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        CALLS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.dealloc(pointer, layout) };
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[test]
fn neither_side_allocates_or_frees_while_playing() {
    let short = clip("steady", &[[0.3; 2]; 4000]);
    let walls = hall(Vec3::splat(8.0), Material::WOOD);
    let (mut space, mut mixer) = Space::new(Limits {
        sounds: 32,
        voices: 8,
        rays: 48,
    });
    for index in 0..16 {
        space
            .stream(tone(200.0), at(index as f32 * 0.2, 0.0, -2.0))
            .unwrap();
    }
    let mut part = [[0.0; 2]; FRAME];
    let mut started = 0;
    let mut counted = 0;
    for index in 0..300 {
        if index == 10 {
            counted = CALLS.load(Ordering::Relaxed);
        }
        let time = index as f32 * SECONDS;
        space.listener.turn = Quat::from_rotation_y(time * 3.0);
        space.listener.position.x = time.sin() * 3.0;
        space.set_openings(&[Opening {
            position: Vec3::new(4.0, 0.0, 0.0),
            open: time.sin().abs(),
        }]);
        started += usize::from(space.play(&short, at(1.0, 0.0, 1.0)).is_some());
        space.update(SECONDS, &walls);
        mixer.fill(&mut part, RATE);
    }
    assert_eq!(CALLS.load(Ordering::Relaxed), counted);
    assert!(started > 100, "{started}");
}
