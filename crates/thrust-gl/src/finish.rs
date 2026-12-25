use crate::device::{Device, Target, Unit};
use crate::programs::Programs;
use crate::targets::Targets;
use crate::texture::Texture;

const SHARPENING: f32 = 0.35;

pub(crate) fn finish(device: &Device, targets: &Targets, programs: &Programs, layer: Option<&Target>) {
    match &targets.resolved {
        Some(resolved) => {
            device.resolve(&targets.scene, resolved, targets.inner);
            device.discard(&targets.scene, true);
        }
        None => device.discard(&targets.scene, false),
    }
    let target = match (layer, &targets.screen, device.has_window()) {
        (Some(layer), ..) => Some(layer),
        (None, Some((target, _)), _) => Some(target),
        (None, None, true) => None,
        (None, None, false) => return,
    };
    let scaled = targets.inner != targets.output;
    let texel = |side: u32| 1.0 / side as f32;
    device.depth_state(false, false, None);
    device.begin(target, targets.output, true, false);
    device.use_program(&programs.copy);
    device.set_texel(
        &programs.copy,
        [
            texel(targets.inner[0]),
            texel(targets.inner[1]),
            if scaled { SHARPENING } else { 0.0 },
        ],
    );
    device.bind_texture(Unit::Source, &targets.picture);
    device.draw_screen();
}

pub(crate) fn cover(device: &Device, targets: &Targets, programs: &Programs, overlay: &Texture) {
    let target = match &targets.screen {
        Some((target, _)) => Some(target),
        None if device.has_window() => None,
        None => Some(targets.finished()),
    };
    device.depth_state(false, false, None);
    device.begin(target, targets.output, false, false);
    device.use_program(&programs.overlay);
    device.bind_texture(Unit::Source, overlay);
    device.blend(true);
    device.draw_screen();
    device.blend(false);
}
