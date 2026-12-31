#![allow(unsafe_code)]

use crate::{PackagedFile, Play};
use std::ffi::{CStr, CString, c_int, c_void};
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::{Mutex, PoisonError};
use winit::error::EventLoopError;
use winit::event_loop::EventLoop;
use winit::platform::android::EventLoopBuilderExtAndroid;
pub use winit::platform::android::activity::AndroidApp;
use winit::platform::android::activity::ndk_sys::ANativeActivity;

static APP: Mutex<Option<AndroidApp>> = Mutex::new(None);
static ACTIVITY: AtomicPtr<ANativeActivity> = AtomicPtr::new(null_mut());

unsafe extern "C" {
    fn ANativeActivity_onCreate(activity: *mut ANativeActivity, saved: *mut c_void, size: usize);
    fn _exit(status: c_int) -> !;
}

#[unsafe(no_mangle)]
unsafe extern "C" fn thrust_activity(activity: *mut ANativeActivity, saved: *mut c_void, size: usize) {
    unsafe {
        ANativeActivity_onCreate(activity, saved, size);
        (*(*activity).callbacks).onDestroy = Some(leave);
    }
    ACTIVITY.store(activity, Ordering::Release);
}

unsafe extern "C" fn leave(_: *mut ANativeActivity) {
    unsafe { _exit(0) }
}

pub(crate) fn orient(wanted: c_int) -> bool {
    let activity = ACTIVITY.load(Ordering::Acquire);
    if activity.is_null() {
        return false;
    }
    let turned = unsafe { call_with_number(activity, c"setRequestedOrientation", wanted) };
    turned.is_some()
}

unsafe fn call_with_number(activity: *mut ANativeActivity, name: &CStr, number: c_int) -> Option<()> {
    unsafe {
        let (vm, object) = ((*activity).vm, (*activity).clazz);
        let mut env = (*activity).env;
        let attach = (**vm).AttachCurrentThread?;
        if attach(vm, (&raw mut env).cast(), null_mut()) != 0 {
            return None;
        }
        let class = (**env).GetObjectClass?(env, object);
        let method = (**env).GetMethodID?(env, class, name.as_ptr(), c"(I)V".as_ptr());
        if !method.is_null() {
            (**env).CallVoidMethod?(env, object, method, number);
        }
        let failed = (**env).ExceptionCheck?(env);
        (**env).ExceptionClear?(env);
        (**env).DeleteLocalRef?(env, class);
        (!method.is_null() && failed == 0).then_some(())
    }
}

pub fn enter(app: AndroidApp, play: Play) {
    *APP.lock().unwrap_or_else(PoisonError::into_inner) = Some(app);
    if let Err(error) = play() {
        crate::show_error("error", &error.to_string());
    }
}

fn app() -> Option<AndroidApp> {
    APP.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

pub(crate) fn event_loop() -> std::result::Result<EventLoop<()>, EventLoopError> {
    let mut builder = EventLoop::builder();
    if let Some(app) = app() {
        builder.with_android_app(app);
    }
    builder.build()
}

pub(crate) fn safe_area([width, height]: [u32; 2]) -> Option<[u32; 4]> {
    let rect = app()?.content_rect();
    let across = |value: i32| (value.max(0) as u32).min(width);
    let down = |value: i32| (value.max(0) as u32).min(height);
    let [left, top] = [across(rect.left), down(rect.top)];
    let size = [
        across(rect.right).checked_sub(left)?,
        down(rect.bottom).checked_sub(top)?,
    ];
    (size[0] > 0 && size[1] > 0).then_some([left, top, size[0], size[1]])
}

pub fn data_folder() -> Option<PathBuf> {
    app()?.internal_data_path()
}

pub fn packaged_file(name: &str) -> Option<PackagedFile> {
    let name = CString::new(name).ok()?;
    let opened = app()?.asset_manager().open(&name)?.open_file_descriptor().ok()?;
    let link = format!("/proc/self/fd/{}", opened.fd.as_raw_fd());
    let start = opened.offset as u64;
    Some(PackagedFile {
        path: std::fs::read_link(link).ok()?,
        part: start..start + opened.size as u64,
    })
}
