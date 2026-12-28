#[cfg(windows)]
#[allow(unsafe_code)]
pub fn show_error(title: &str, text: &str) {
    use std::ffi::c_void;
    use std::ptr;

    const ICON_ERROR: u32 = 0x10;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(owner: *mut c_void, text: *const u16, title: *const u16, kind: u32) -> i32;
    }

    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (title, text) = (wide(title), wide(text));
    unsafe { MessageBoxW(ptr::null_mut(), text.as_ptr(), title.as_ptr(), ICON_ERROR) };
}

#[cfg(target_family = "wasm")]
pub fn show_error(title: &str, text: &str) {
    web_sys::console::error_1(&format!("{title}: {text}").into());
    crate::web::tell_state("failed", text);
}

#[cfg(not(any(windows, target_family = "wasm")))]
pub fn show_error(title: &str, text: &str) {
    eprintln!("{title}: {text}");
    #[cfg(target_os = "macos")]
    if std::os::unix::process::parent_id() == 1 {
        let _ = std::process::Command::new("/usr/bin/osascript")
            .args(["-e", "on run words", "-e"])
            .arg("display alert (item 1 of words) message (item 2 of words) as critical")
            .args(["-e", "end run", "--", title, text])
            .output();
    }
}
