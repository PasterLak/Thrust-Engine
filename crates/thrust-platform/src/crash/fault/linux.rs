#![allow(unsafe_code)]

use super::super::wrong;
use super::{FRAMES, Fall, Frames, tell};
use std::ffi::{CStr, c_int, c_void};
use std::mem::MaybeUninit;
use std::ptr;
use std::sync::atomic::Ordering;
use thrust_core::Result;

const SIGNALS: [c_int; 5] = [
    libc::SIGSEGV,
    libc::SIGBUS,
    libc::SIGILL,
    libc::SIGFPE,
    libc::SIGABRT,
];
pub const GAVE_UP: Option<u32> = Some(libc::SIGABRT as u32);
const FULL: u32 = 1 << 16;
const NEAR: usize = 1 << 16;

pub fn arm() -> Result<()> {
    let mut first = [ptr::null_mut(); 1];
    unsafe { libc::backtrace(first.as_mut_ptr(), 1) };
    let mut action = unsafe { MaybeUninit::<libc::sigaction>::zeroed().assume_init() };
    action.sa_sigaction = caught as *const () as usize;
    action.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK;
    for signal in SIGNALS {
        if unsafe { libc::sigaction(signal, &action, ptr::null_mut()) } != 0 {
            return Err(wrong(std::io::Error::last_os_error()));
        }
    }
    Ok(())
}

fn registers(context: &libc::ucontext_t) -> [usize; 2] {
    let machine = &context.uc_mcontext;
    #[cfg(target_arch = "x86_64")]
    let both = [libc::REG_RIP, libc::REG_RSP].map(|register| machine.gregs[register as usize] as usize);
    #[cfg(target_arch = "aarch64")]
    let both = [machine.pc as usize, machine.sp as usize];
    both
}

unsafe extern "C" fn caught(signal: c_int, info: *const libc::siginfo_t, context: *const c_void) {
    let [code, stack] = registers(unsafe { &*context.cast() });
    let touched = unsafe { (*info).si_addr() }.addr();
    let full = [libc::SIGSEGV, libc::SIGBUS].contains(&signal) && touched.abs_diff(stack) < NEAR;
    let fall = Fall {
        code: signal as u32 | if full { FULL } else { 0 },
        thread: unsafe { libc::gettid() } as u32,
        touched,
        address: ptr::with_exposed_provenance_mut(code),
    };
    tell(&fall, |frames: &Frames| {
        if full {
            frames[0].store(fall.address, Ordering::Relaxed);
        } else {
            unsafe { libc::backtrace(frames.as_ptr().cast_mut().cast(), FRAMES as c_int) };
        }
    });
    unsafe {
        libc::signal(signal, libc::SIG_DFL);
        libc::raise(signal);
    }
}

pub fn module(address: *mut c_void) -> Option<(String, usize)> {
    let mut found = MaybeUninit::<libc::Dl_info>::zeroed();
    let found = unsafe {
        if libc::dladdr(address, found.as_mut_ptr()) == 0 {
            return None;
        }
        found.assume_init()
    };
    if found.dli_fname.is_null() {
        return None;
    }
    let path = unsafe { CStr::from_ptr(found.dli_fname) }.to_string_lossy();
    let file = path.rsplit('/').next().unwrap_or_default();
    Some((file.to_owned(), found.dli_fbase.addr()))
}

pub fn name(code: u32) -> (String, bool) {
    let signal = (code & !FULL) as c_int;
    let what = match signal {
        _ if code & FULL != 0 => "the stack is full",
        libc::SIGSEGV | libc::SIGBUS => "forbidden memory",
        libc::SIGILL => "unknown instruction",
        libc::SIGFPE => "division by zero",
        _ => "the program gave up",
    };
    (
        format!("{what} (signal {signal})"),
        [libc::SIGSEGV, libc::SIGBUS].contains(&signal),
    )
}
