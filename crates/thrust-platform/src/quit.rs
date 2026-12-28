#![allow(unsafe_code)]

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, Imp, NSObject, Sel};
use objc2::{class, ffi, msg_send, sel};
use objc2_foundation::NSArray;

const NOT_NOW: usize = 0;
const AT_ONCE: usize = 1;
const TYPES: &std::ffi::CStr = c"Q@:@";

extern "C-unwind" fn should_quit(_: &AnyObject, _: Sel, app: &AnyObject) -> usize {
    let windows: Retained<NSArray<NSObject>> = unsafe { msg_send![app, windows] };
    let mut asked = false;
    for window in windows.iter() {
        let owner: Option<Retained<NSObject>> = unsafe { msg_send![&*window, delegate] };
        let Some(owner) = owner else { continue };
        let listens: Bool = unsafe { msg_send![&*owner, respondsToSelector: sel!(windowShouldClose:)] };
        if listens.as_bool() {
            let _: Bool = unsafe { msg_send![&*owner, windowShouldClose: &*window] };
            asked = true;
        }
    }
    if asked { NOT_NOW } else { AT_ONCE }
}

pub(crate) fn attach() {
    type Answer = extern "C-unwind" fn(&AnyObject, Sel, &AnyObject) -> usize;
    unsafe {
        let app: Retained<NSObject> = msg_send![class!(NSApplication), sharedApplication];
        let owner: Option<Retained<NSObject>> = msg_send![&*app, delegate];
        let Some(owner) = owner else { return };
        let class = std::ptr::from_ref(owner.class()).cast_mut();
        let answer = std::mem::transmute::<Answer, Imp>(should_quit);
        ffi::class_addMethod(class, sel!(applicationShouldTerminate:), answer, TYPES.as_ptr());
        let none: Option<&NSObject> = None;
        let _: () = msg_send![&*app, setDelegate: none];
        let _: () = msg_send![&*app, setDelegate: &*owner];
    }
}
