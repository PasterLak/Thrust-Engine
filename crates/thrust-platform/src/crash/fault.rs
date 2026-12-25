#![allow(unsafe_code)]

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
const FROM_ADDRESS: u32 = 4;
const UNCHANGED_COUNT: u32 = 2;
const END_THE_PROGRAM: i32 = 1;
const PATIENCE: u32 = 500;

#[repr(C)]
struct Record {
    code: u32,
    flags: u32,
    next: *const Record,
    address: *mut c_void,
    count: u32,
    details: [usize; 15],
}

#[repr(C)]
struct Pointers {
    record: *const Record,
    context: *const c_void,
}

type Filter = unsafe extern "system" fn(*const Pointers) -> i32;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetUnhandledExceptionFilter(filter: Option<Filter>) -> *const c_void;
    fn RtlCaptureStackBackTrace(skip: u32, count: u32, frames: *mut *mut c_void, hash: *mut u32) -> u16;
    fn GetModuleHandleExW(flags: u32, address: *const u16, module: *mut *mut c_void) -> i32;
    fn GetModuleFileNameW(module: *mut c_void, name: *mut u16, room: u32) -> u32;
    fn GetCurrentThreadId() -> u32;
}

struct Fault {
    code: AtomicU32,
    thread: AtomicU32,
    touched: AtomicUsize,
    address: AtomicPtr<c_void>,
    frames: [AtomicPtr<c_void>; FRAMES],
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
        let (cause, stack) = describe();
        watch.write(&cause, &stack);
        FAULT.done.store(true, Ordering::Release);
    };
    let reporter = std::thread::Builder::new().name(NAME.into()).spawn(report);
    let _ = REPORTER.set(reporter.map_err(wrong)?.thread().clone());
    unsafe { SetUnhandledExceptionFilter(Some(caught)) };
    Ok(())
}

unsafe extern "system" fn caught(pointers: *const Pointers) -> i32 {
    if !FAULT.begun.swap(true, Ordering::AcqRel) {
        let record = unsafe { &*(*pointers).record };
        FAULT.code.store(record.code, Ordering::Relaxed);
        FAULT.address.store(record.address, Ordering::Relaxed);
        FAULT.touched.store(record.details[1], Ordering::Relaxed);
        FAULT
            .thread
            .store(unsafe { GetCurrentThreadId() }, Ordering::Relaxed);
        let frames = FAULT.frames.as_ptr().cast_mut().cast();
        unsafe { RtlCaptureStackBackTrace(0, FRAMES as u32, frames, ptr::null_mut()) };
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
    END_THE_PROGRAM
}

fn place(address: *mut c_void) -> String {
    let (mut module, mut name) = (ptr::null_mut(), [0; 512]);
    let flags = FROM_ADDRESS | UNCHANGED_COUNT;
    let known = unsafe { GetModuleHandleExW(flags, address.cast(), &mut module) } != 0;
    if !known {
        return format!("{address:p}");
    }
    let length = unsafe { GetModuleFileNameW(module, name.as_mut_ptr(), name.len() as u32) };
    let path = String::from_utf16_lossy(&name[..(length as usize).min(name.len())]);
    let file = path.rsplit('\\').next().unwrap_or_default();
    format!("{file}+0x{:x}", address.addr() - module.addr())
}

fn describe() -> (String, String) {
    let code = FAULT.code.load(Ordering::Relaxed);
    let what = match code {
        0xc000_0005 => "forbidden memory",
        0xc000_00fd => "the stack is full",
        0xc000_001d => "unknown instruction",
        0xc000_0094 => "division by zero",
        0x8000_0003 => "breakpoint",
        _ => "exception of the system",
    };
    let mut cause = format!(
        "{what} (0x{code:08x}) at {}",
        place(FAULT.address.load(Ordering::Relaxed))
    );
    if code == 0xc000_0005 {
        let _ = write!(cause, ", touched 0x{:x}", FAULT.touched.load(Ordering::Relaxed));
    }
    let _ = write!(cause, ", system thread {}", FAULT.thread.load(Ordering::Relaxed));
    let frames = FAULT.frames.iter().map(|frame| frame.load(Ordering::Relaxed));
    let frames = frames.take_while(|frame| !frame.is_null());
    let stack = frames.fold(String::new(), |all, frame| all + &place(frame) + "\n");
    (cause, stack)
}
