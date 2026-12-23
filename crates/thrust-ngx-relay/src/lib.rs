#![allow(unsafe_code, clippy::missing_safety_doc)]

use std::sync::atomic::{AtomicU32, Ordering};

static LAST: AtomicU32 = AtomicU32::new(0);

type Target = unsafe extern "C" fn(usize, usize, usize, usize, usize, usize, usize, usize, usize) -> u32;

#[unsafe(no_mangle)]
#[inline(never)]
pub unsafe extern "C" fn relay(target: Target, arguments: *const [usize; 9]) -> u32 {
    let status = unsafe {
        let [a, b, c, d, e, f, g, h, i] = *arguments;
        target(a, b, c, d, e, f, g, h, i)
    };
    LAST.store(status, Ordering::SeqCst);
    status
}
