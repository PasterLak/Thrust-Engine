use std::path::PathBuf;

const CHOSEN: &str = "XR_RUNTIME_JSON";

pub fn headset_runtime() -> Option<PathBuf> {
    match std::env::var_os(CHOSEN) {
        Some(path) if !path.is_empty() => Some(path.into()),
        _ => active(),
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn active() -> Option<PathBuf> {
    use std::ffi::{OsString, c_void};
    use std::os::windows::ffi::OsStringExt;
    use std::ptr;

    const LOCAL_MACHINE: isize = 0x8000_0002_u32 as i32 as isize;
    const TEXT: u32 = 2;
    const LONGEST: usize = 1024;

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegGetValueW(
            key: isize,
            place: *const u16,
            name: *const u16,
            flags: u32,
            kind: *mut u32,
            data: *mut c_void,
            bytes: *mut u32,
        ) -> i32;
    }

    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (place, name) = (wide("SOFTWARE\\Khronos\\OpenXR\\1"), wide("ActiveRuntime"));
    let mut text = [0u16; LONGEST];
    let mut bytes = size_of_val(&text) as u32;
    let status = unsafe {
        RegGetValueW(
            LOCAL_MACHINE,
            place.as_ptr(),
            name.as_ptr(),
            TEXT,
            ptr::null_mut(),
            text.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    let length = text.iter().position(|unit| *unit == 0)?;
    (status == 0 && length > 0).then(|| OsString::from_wide(&text[..length]).into())
}

#[cfg(not(windows))]
fn active() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config"));
    let user = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or(home);
    let folders = user.into_iter().chain(["/etc/xdg".into(), "/etc".into()]);
    folders
        .map(|folder| folder.join("openxr/1/active_runtime.json"))
        .find(|path| path.is_file())
}
