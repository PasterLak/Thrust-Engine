#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Orientation {
    #[default]
    Free,
    Landscape,
    Portrait,
}

#[cfg(target_os = "android")]
pub fn set_orientation(wanted: Orientation) -> bool {
    crate::android::orient(match wanted {
        Orientation::Free => -1,
        Orientation::Landscape => 6,
        Orientation::Portrait => 7,
    })
}

#[cfg(not(target_os = "android"))]
pub fn set_orientation(_: Orientation) -> bool {
    false
}
