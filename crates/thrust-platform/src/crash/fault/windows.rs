#![allow(unsafe_code)]

use super::{FRAMES, Fall, Frames, tell};
use std::ffi::c_void;
use std::ptr;
use thrust_core::Result;

const FROM_ADDRESS: u32 = 4;
const UNCHANGED_COUNT: u32 = 2;
const END_THE_PROGRAM: i32 = 1;
pub const GAVE_UP: Option<u32> = None;
const FORBIDDEN: u32 = 0xc000_0005;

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

pub fn arm() -> Result<()> {
    unsafe { SetUnhandledExceptionFilter(Some(caught)) };
    Ok(())
}

unsafe extern "system" fn caught(pointers: *const Pointers) -> i32 {
    let record = unsafe { &*(*pointers).record };
    let fall = Fall {
        code: record.code,
        thread: unsafe { GetCurrentThreadId() },
        touched: record.details[1],
        address: record.address,
    };
    tell(&fall, |frames: &Frames| {
        let frames = frames.as_ptr().cast_mut().cast();
        unsafe { RtlCaptureStackBackTrace(0, FRAMES as u32, frames, ptr::null_mut()) };
    });
    END_THE_PROGRAM
}

pub fn module(address: *mut c_void) -> Option<(String, usize)> {
    let (mut module, mut name) = (ptr::null_mut(), [0; 512]);
    let flags = FROM_ADDRESS | UNCHANGED_COUNT;
    if unsafe { GetModuleHandleExW(flags, address.cast(), &mut module) } == 0 {
        return None;
    }
    let length = unsafe { GetModuleFileNameW(module, name.as_mut_ptr(), name.len() as u32) };
    let path = String::from_utf16_lossy(&name[..(length as usize).min(name.len())]);
    let file = path.rsplit('\\').next().unwrap_or_default();
    Some((file.to_owned(), module.addr()))
}

pub fn name(code: u32) -> (String, bool) {
    let what = match code {
        FORBIDDEN => "forbidden memory",
        0xc000_00fd => "the stack is full",
        0xc000_001d => "unknown instruction",
        0xc000_0094 => "division by zero",
        0x8000_0003 => "breakpoint",
        _ => "exception of the system",
    };
    (format!("{what} (0x{code:08x})"), code == FORBIDDEN)
}
