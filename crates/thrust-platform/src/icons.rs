use winit::dpi::PhysicalSize;
use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
use winit::window::{Icon, WindowAttributes};

pub(crate) fn with_icons(attributes: WindowAttributes) -> WindowAttributes {
    const PROJECT_ICON: u16 = 1;
    const ENGINE_ICON: u16 = 32000;
    let icon = |side: u32| {
        let size = Some(PhysicalSize::new(side, side));
        [PROJECT_ICON, ENGINE_ICON]
            .into_iter()
            .find_map(|id| Icon::from_resource(id, size).ok())
    };
    attributes.with_window_icon(icon(32)).with_taskbar_icon(icon(64))
}
