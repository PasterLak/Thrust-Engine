#[cfg(windows)]
mod system {
    #![allow(unsafe_code)]

    use std::ffi::c_void;
    use std::ptr;

    const TEXT: u32 = 13;
    const MOVABLE: u32 = 2;
    const TRIES: u32 = 5;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn OpenClipboard(window: *mut c_void) -> i32;
        fn CloseClipboard() -> i32;
        fn EmptyClipboard() -> i32;
        fn GetClipboardData(format: u32) -> *mut c_void;
        fn SetClipboardData(format: u32, data: *mut c_void) -> *mut c_void;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalAlloc(flags: u32, bytes: usize) -> *mut c_void;
        fn GlobalFree(data: *mut c_void) -> *mut c_void;
        fn GlobalLock(data: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(data: *mut c_void) -> i32;
        fn GlobalSize(data: *mut c_void) -> usize;
    }

    struct Opened;

    impl Opened {
        fn new() -> Option<Self> {
            for _ in 0..TRIES {
                if unsafe { OpenClipboard(ptr::null_mut()) } != 0 {
                    return Some(Self);
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            None
        }
    }

    impl Drop for Opened {
        fn drop(&mut self) {
            unsafe { CloseClipboard() };
        }
    }

    pub fn read(most: usize) -> Option<String> {
        let _opened = Opened::new()?;
        let data = unsafe { GetClipboardData(TEXT) };
        if data.is_null() {
            return None;
        }
        let place = unsafe { GlobalLock(data) }.cast::<u16>();
        if place.is_null() {
            return None;
        }
        let count = unsafe { GlobalSize(data) } / 2;
        let letters = unsafe { std::slice::from_raw_parts(place, count.min(most)) };
        let end = letters.iter().position(|letter| *letter == 0);
        let text = String::from_utf16_lossy(&letters[..end.unwrap_or(letters.len())]);
        unsafe { GlobalUnlock(data) };
        Some(text)
    }

    pub fn write(text: &str) -> bool {
        let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
        let letters: Vec<u16> = text.encode_utf16().chain([0]).collect();
        let Some(_opened) = Opened::new() else {
            return false;
        };
        let data = unsafe { GlobalAlloc(MOVABLE, letters.len() * 2) };
        if data.is_null() {
            return false;
        }
        let place = unsafe { GlobalLock(data) }.cast::<u16>();
        if !place.is_null() {
            unsafe { ptr::copy_nonoverlapping(letters.as_ptr(), place, letters.len()) };
            unsafe { GlobalUnlock(data) };
            unsafe { EmptyClipboard() };
            if !unsafe { SetClipboardData(TEXT, data) }.is_null() {
                return true;
            }
        }
        unsafe { GlobalFree(data) };
        false
    }
}

#[cfg(not(windows))]
mod system {
    use std::sync::{Mutex, PoisonError};

    static KEPT: Mutex<String> = Mutex::new(String::new());

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    mod shared {
        use std::io::Write;
        use std::process::{Command, Stdio};

        const PUT: [&[&str]; 3] = [&["pbcopy"], &["wl-copy"], &["xclip", "-selection", "clipboard"]];
        const GET: [&[&str]; 3] = [
            &["pbpaste"],
            &["wl-paste", "-n"],
            &["xclip", "-selection", "clipboard", "-o"],
        ];

        fn program(words: &[&str]) -> Command {
            let mut command = Command::new(words[0]);
            command.args(&words[1..]).stderr(Stdio::null());
            if cfg!(target_os = "macos") {
                command.env("LC_CTYPE", "UTF-8");
            }
            command
        }

        pub fn read() -> Option<String> {
            let given = |words: &&[&str]| {
                let output = program(words).output().ok()?;
                let text = || String::from_utf8_lossy(&output.stdout).into_owned();
                output.status.success().then(text)
            };
            GET.iter().find_map(given)
        }

        pub fn write(text: &str) {
            for words in PUT {
                let Ok(mut child) = program(words).stdin(Stdio::piped()).spawn() else {
                    continue;
                };
                if let Some(mut pipe) = child.stdin.take() {
                    let _sent = pipe.write_all(text.as_bytes());
                }
                if child.wait().is_ok_and(|status| status.success()) {
                    return;
                }
            }
        }
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    mod shared {
        pub fn read() -> Option<String> {
            None
        }

        #[cfg_attr(not(target_family = "wasm"), allow(unused_variables))]
        pub fn write(text: &str) {
            #[cfg(target_family = "wasm")]
            if let Some(window) = web_sys::window() {
                let clipboard = window.navigator().clipboard();
                if !wasm_bindgen::JsValue::is_undefined(clipboard.as_ref()) {
                    let _sent = clipboard.write_text(text);
                }
            }
        }
    }

    pub fn read(most: usize) -> Option<String> {
        let kept = || {
            let kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
            (!kept.is_empty()).then(|| kept.clone())
        };
        let text = shared::read().or_else(kept)?;
        Some(text.chars().take(most).collect())
    }

    pub fn write(text: &str) -> bool {
        shared::write(text);
        let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
        text.clone_into(&mut kept);
        true
    }
}

const MOST_LETTERS: usize = 1 << 20;

pub fn clipboard() -> Option<String> {
    system::read(MOST_LETTERS).map(|text| text.replace("\r\n", "\n"))
}

pub fn set_clipboard(text: &str) -> bool {
    system::write(text)
}
