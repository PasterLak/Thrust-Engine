#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux as system;
#[cfg(windows)]
use windows as system;

use super::report::REPORTER as NAME;
use super::{Watch, wrong};
use std::ffi::c_void;
use std::fmt::Write;
use std::ptr;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicUsize, Ordering};
use std::thread::Thread;
use std::time::Duration;
use thrust_core::Result;

const FRAMES: usize = 48;
const PATIENCE: u32 = 500;

type Frames = [AtomicPtr<c_void>; FRAMES];

struct Fall {
    code: u32,
    thread: u32,
    touched: usize,
    address: *mut c_void,
}

struct Fault {
    code: AtomicU32,
    thread: AtomicU32,
    touched: AtomicUsize,
    address: AtomicPtr<c_void>,
    frames: Frames,
    begun: AtomicBool,
    ready: AtomicBool,
    done: AtomicBool,
}

static FAULT: Fault = Fault {
    code: AtomicU32::new(0),
    thread: AtomicU32::new(0),
    touched: AtomicUsize::new(0),
    address: AtomicPtr::new(ptr::null_mut()),
    frames: [const { AtomicPtr::new(ptr::null_mut()) }; FRAMES],
    begun: AtomicBool::new(false),
    ready: AtomicBool::new(false),
    done: AtomicBool::new(false),
};
static REPORTER: OnceLock<Thread> = OnceLock::new();

pub fn watch(watch: &'static Watch) -> Result<()> {
    let report = move || {
        while !FAULT.ready.load(Ordering::Acquire) {
            std::thread::park();
        }
        let after_panic = system::GAVE_UP == Some(FAULT.code.load(Ordering::Relaxed))
            && watch.written.load(Ordering::Relaxed) > 0;
        if !after_panic {
            let (cause, stack) = describe();
            watch.write(&cause, &stack);
        }
        FAULT.done.store(true, Ordering::Release);
    };
    let reporter = std::thread::Builder::new().name(NAME.into()).spawn(report);
    let _ = REPORTER.set(reporter.map_err(wrong)?.thread().clone());
    system::arm()
}

fn tell(fall: &Fall, trace: impl FnOnce(&Frames)) {
    if !FAULT.begun.swap(true, Ordering::AcqRel) {
        FAULT.code.store(fall.code, Ordering::Relaxed);
        FAULT.address.store(fall.address, Ordering::Relaxed);
        FAULT.touched.store(fall.touched, Ordering::Relaxed);
        FAULT.thread.store(fall.thread, Ordering::Relaxed);
        trace(&FAULT.frames);
        FAULT.ready.store(true, Ordering::Release);
        if let Some(reporter) = REPORTER.get() {
            reporter.unpark();
        }
    }
    for _ in 0..PATIENCE {
        if FAULT.done.load(Ordering::Acquire) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn place(address: *mut c_void) -> String {
    match system::module(address) {
        Some((file, start)) => format!("{file}+0x{:x}", address.addr() - start),
        None => format!("{address:p}"),
    }
}

fn describe() -> (String, String) {
    let code = FAULT.code.load(Ordering::Relaxed);
    let (what, touches) = system::name(code);
    let mut cause = format!("{what} at {}", place(FAULT.address.load(Ordering::Relaxed)));
    if touches {
        let _ = write!(cause, ", touched 0x{:x}", FAULT.touched.load(Ordering::Relaxed));
    }
    let _ = write!(cause, ", system thread {}", FAULT.thread.load(Ordering::Relaxed));
    let frames = FAULT.frames.iter().map(|frame| frame.load(Ordering::Relaxed));
    let frames = frames.take_while(|frame| !frame.is_null());
    let stack = frames.fold(String::new(), |all, frame| all + &place(frame) + "\n");
    (cause, stack)
}
