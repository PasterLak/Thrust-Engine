use winit::platform::wayland::WindowAttributesExtWayland;
use winit::window::WindowAttributes;

pub(crate) fn named(attributes: WindowAttributes) -> WindowAttributes {
    let program = std::env::current_exe().ok();
    match program.as_deref().and_then(|path| path.file_name()?.to_str()) {
        Some(name) => attributes.with_name(name, name),
        None => attributes,
    }
}
