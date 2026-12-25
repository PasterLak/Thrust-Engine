#![allow(unsafe_code, clippy::unwrap_used)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use thrust_animation::{Act, Grade, PackedClip, Shell, Sight, Troupe, TroupeDesc};
use thrust_asset::{Bind, Channel, Clip, Interpolation, Joint, Local, Skeleton, Track};
use thrust_core::math::{Affine3A, Quat, Vec3};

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

fn limb() -> (Skeleton, Clip) {
    let joint = |index: usize| Joint {
        name: String::new(),
        parent: index.checked_sub(1),
        rest: Local {
            position: Vec3::Y * 0.3,
            ..Local::IDENTITY
        },
    };
    let bind = |joint| Bind {
        joint,
        inverse: Affine3A::IDENTITY,
    };
    let skeleton = Skeleton {
        joints: (0..6).map(joint).collect(),
        binds: (0..6).map(bind).collect(),
        morphs: Vec::new(),
    };
    let times: Vec<f32> = (0..=20).map(|key| key as f32 * 0.05).collect();
    let turn = |time: &f32| Quat::from_rotation_x((time * std::f32::consts::TAU).sin() * 0.4);
    let track = |joint| Track {
        joint,
        times: times.clone(),
        interpolation: Interpolation::Linear,
        channel: Channel::Rotation(times.iter().map(turn).collect()),
    };
    let clip = Clip {
        name: String::new(),
        duration: 1.0,
        tracks: (0..6).map(track).collect(),
    };
    (skeleton, clip)
}

#[test]
fn a_moving_crowd_neither_allocates_nor_frees() {
    let (skeleton, clip) = limb();
    let packed = PackedClip::new(&clip, &skeleton, &Shell::new(&skeleton), 0.01).unwrap();
    let grade = |reach, every| Grade {
        skeleton: skeleton.clone(),
        clips: vec![packed.clone(); 2],
        reach,
        every,
    };
    let desc = TroupeDesc {
        members: 1000,
        own: 24,
        phases: 16,
        fade: 0.2,
        unseen: 30.0,
        radius: 1.0,
        acts: vec![Act { clip: 0, speed: 1.0 }, Act { clip: 1, speed: 1.6 }],
        grades: vec![grade(12.0, 1), grade(30.0, 2), grade(200.0, 3)],
    };
    let mut troupe = Troupe::new(desc).unwrap();
    let place = |member: usize| Vec3::new((member % 40) as f32 - 20.0, 0.0, (member / 40) as f32);
    for member in 0..1000 {
        troupe.enter(member, place(member), member % 2, member as f32 * 0.17 % 1.0);
    }
    let mut bones = [Affine3A::IDENTITY; 6];
    let mut calls = 0;
    let mut poses = 0;
    for frame in 0..400 {
        if frame == 10 {
            calls = CALLS.load(Ordering::Relaxed);
        }
        let turn = Quat::from_rotation_y(frame as f32 * 0.03);
        let sight = Sight::new(Vec3::new(0.0, 1.0, 12.0), turn * Vec3::Z, 0.9, 1.6);
        let changed = frame * 7 % 1000;
        troupe.play(changed, frame / 200 % 2);
        troupe.place(changed, place(changed) + Vec3::X);
        if frame % 50 == 0 {
            troupe.leave(changed);
            troupe.enter(changed, place(changed), 1, 0.4);
        }
        troupe.plan(&sight, 1.0 / 60.0);
        for index in 0..troupe.jobs().len() {
            let job = troupe.jobs()[index];
            troupe.pose(job, &mut bones, &mut [], |_, _| ());
            poses += 1;
        }
    }
    assert_eq!(CALLS.load(Ordering::Relaxed) - calls, 0);
    assert!(poses > 400 * 24, "{poses}");
}
