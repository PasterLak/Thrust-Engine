#[cfg(windows)]
#[allow(unsafe_code)]
pub fn languages() -> Vec<String> {
    const BY_NAME: u32 = 8;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserPreferredUILanguages(kind: u32, count: *mut u32, names: *mut u16, room: *mut u32) -> i32;
    }

    let (mut count, mut names) = (0, [0_u16; 512]);
    let mut room = names.len() as u32;
    let found = unsafe { GetUserPreferredUILanguages(BY_NAME, &mut count, names.as_mut_ptr(), &mut room) };
    if found == 0 {
        return Vec::new();
    }
    let names = names[..(room as usize).min(names.len())].split(|letter| *letter == 0);
    let names = names.filter(|name| !name.is_empty());
    names.map(String::from_utf16_lossy).collect()
}

#[cfg(target_family = "wasm")]
pub fn languages() -> Vec<String> {
    let names = web_sys::window().map(|window| window.navigator().languages());
    let names = names.iter().flat_map(|names| names.iter());
    names.filter_map(|name| name.as_string()).collect()
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
pub fn languages() -> Vec<String> {
    let names = objc2_foundation::NSLocale::preferredLanguages();
    names.iter().map(|name| name.to_string()).collect()
}

#[cfg(not(any(windows, target_family = "wasm", target_os = "macos", target_os = "ios")))]
pub fn languages() -> Vec<String> {
    let words =
        ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"].map(|name| std::env::var(name).unwrap_or_default());
    let names = words.iter().flat_map(|words| words.split(':'));
    let names = names.map(|name| name.split(['.', '@']).next().unwrap_or_default());
    let known = names.filter(|name| !name.is_empty() && *name != "C" && *name != "POSIX");
    known.map(|name| name.replace('_', "-")).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn languages_have_plain_names() {
        for name in super::languages() {
            assert!(
                name.len() >= 2 && name.is_ascii() && !name.contains('_'),
                "{name}"
            );
        }
    }
}
