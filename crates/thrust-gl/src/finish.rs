use crate::device::{Device, Target, Unit};
use crate::programs::Programs;
use crate::targets::Targets;
use crate::texture::Texture;

const SHARPENING: f32 = 0.35;

#[derive(Clone, Copy, Default)]
pub(crate) struct Finishing {
    pub blurs: bool,
    pub grades: bool,
}

pub(crate) fn finish(
    device: &Device,
    targets: &mut Targets,
    programs: &Programs,
    layer: Option<&Target>,
    wanted: Finishing,
) {
    if let Some(looks) = targets.looks.as_ref().filter(|_| wanted.blurs) {
        looks.keep_depth(device, &targets.scene, targets.inner);
    }
    let changed = wanted.blurs || wanted.grades;
    targets.on_screen = targets.screen.is_some() && (changed || targets.inner != targets.output);
    match &targets.resolved {
        Some(resolved) => {
            device.resolve(&targets.scene, resolved, targets.inner);
            device.discard(&targets.scene, true);
        }
        None => device.discard(&targets.scene, false),
    }
    let target = match (layer, &targets.screen, device.has_window()) {
        (Some(layer), ..) => Some(layer),
        (None, Some((target, _)), _) if targets.on_screen => Some(target),
        (None, None, true) => None,
        _ => return,
    };
    let scaled = targets.inner[1] < targets.output[1];
    let texel = |side: u32| 1.0 / side as f32;
    device.depth_state(false, false, None);
    device.begin(target, targets.output, true, false);
    let program = if changed { &programs.finish } else { &programs.copy };
    device.use_program(program);
    device.set_texel(
        program,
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
    let target = (!device.has_window()).then(|| targets.finished());
    device.depth_state(false, false, None);
    device.begin(target, targets.output, false, false);
    device.use_program(&programs.overlay);
    device.bind_texture(Unit::Source, overlay);
    device.blend(true);
    device.draw_screen();
    device.blend(false);
}
