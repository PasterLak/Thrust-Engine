#[cfg(windows)]
const PLACES: [&str; 2] = ["C:/Windows/Fonts/segoeui.ttf", "C:/Windows/Fonts/arial.ttf"];
#[cfg(target_os = "macos")]
const PLACES: [&str; 2] = [
    "/System/Library/Fonts/Supplemental/Arial.ttf",
    "/Library/Fonts/Arial.ttf",
];
#[cfg(target_os = "ios")]
const PLACES: [&str; 2] = [
    "/System/Library/Fonts/Core/Helvetica.ttc",
    "/System/Library/Fonts/Core/HelveticaNeue.ttc",
];
#[cfg(target_os = "android")]
const PLACES: [&str; 2] = ["/system/fonts/Roboto-Regular.ttf", "/system/fonts/DroidSans.ttf"];
#[cfg(not(any(windows, target_os = "macos", target_os = "ios", target_os = "android")))]
const PLACES: [&str; 9] = [
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
    "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
    "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
    "/usr/share/fonts/noto/NotoSans-Regular.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
    "/usr/share/fonts/liberation-sans-fonts/LiberationSans-Regular.ttf",
    "/usr/share/fonts/liberation/LiberationSans-Regular.ttf",
    "/usr/share/fonts/google-noto/NotoSans-Regular.ttf",
];

pub fn system_font() -> Option<Vec<u8>> {
    let root = if cfg!(target_os = "ios") {
        std::env::var("IPHONE_SIMULATOR_ROOT").unwrap_or_default()
    } else {
        String::new()
    };
    PLACES
        .iter()
        .find_map(|place| std::fs::read(format!("{root}{place}")).ok())
}
