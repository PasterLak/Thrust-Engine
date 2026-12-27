use crate::backend::{Backend, Frame, Layer, Look};
use thrust_core::Result;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    Shadow(usize),
    LampShadow(usize),
    Probe(usize),
    Mirror,
    Film,
    Scene,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Shadow(usize),
    LampShadow(usize),
    Early,
    Solid,
    Paint,
    Sky,
    Water,
    Veil,
    Tint,
    Glass,
    Particles,
}

impl Step {
    pub fn depth_only(self) -> bool {
        self.casts() || self == Self::Early
    }

    pub fn casts(self) -> bool {
        matches!(self, Self::Shadow(_) | Self::LampShadow(_))
    }

    fn layer(self) -> Layer {
        match self {
            Self::Water => Layer::Water,
            Self::Veil => Layer::Veil,
            Self::Tint | Self::Glass => Layer::Glass,
            _ => Layer::Solid,
        }
    }

    fn look(self, look: Look) -> Look {
        Look {
            bumpy: look.bumpy && !self.depth_only(),
            layered: look.layered && !self.depth_only(),
            shader: if self.depth_only() { 0 } else { look.shader },
            ..look
        }
    }
}

pub(crate) fn shadows<B: Backend>(device: &mut B, frame: &Frame<B>) -> Result<()> {
    for (layer, view) in frame.shadows() {
        device.begin_target(frame, Target::Shadow(layer))?;
        walk(device, frame, view, Step::Shadow(layer));
        if let (Some(soil), Some(cascade)) = (frame.soil, &frame.cascades[layer]) {
            soil.cast(device, cascade);
            device.end_ground(frame);
        }
        if let Some((specks, kinds, count)) = frame.casting_particles() {
            device.set_step(Step::Shadow(layer));
            device.cast_particles(layer, specks, kinds, count);
        }
        device.end_target();
    }
    if let Some(soil) = frame.soil.filter(|soil| soil.is_shade_due())
        && let Some(shade) = soil.shade()
    {
        device.begin_far_shade()?;
        device.set_step(Step::Shadow(0));
        soil.cast(device, &shade);
        device.end_ground(frame);
        device.end_target();
    }
    for (layer, lens, view) in frame.lamp_faces() {
        device.begin_target(frame, Target::LampShadow(layer))?;
        device.set_lens(lens);
        walk(device, frame, view, Step::LampShadow(layer));
        device.end_target();
    }
    Ok(())
}

pub(crate) fn probe<B: Backend>(device: &mut B, frame: &Frame<B>, face: usize) -> Result<()> {
    device.begin_target(frame, Target::Probe(face))?;
    let covered = ground(device, frame, true);
    if covered {
        device.set_step(Step::Sky);
        device.draw_sky();
        device.forget_depth();
    }
    walk(device, frame, frame.view, Step::Solid);
    ground(device, frame, false);
    if !covered {
        device.set_step(Step::Sky);
        device.draw_sky();
    }
    walk(device, frame, frame.view, Step::Water);
    if frame.particles_around() {
        particles(device, frame);
    }
    device.end_target();
    Ok(())
}

pub(crate) fn scene<B: Backend>(device: &mut B, frame: &Frame<B>, target: Target, early: bool) -> Result<()> {
    device.begin_target(frame, target)?;
    let covered = ground(device, frame, true);
    if covered {
        device.set_step(Step::Sky);
        device.draw_sky();
        device.forget_depth();
    }
    if frame.occludes || early && !device.limits().hides_covered {
        walk(device, frame, frame.view, Step::Early);
    }
    if frame.occludes {
        device.occlude(frame);
    }
    walk(device, frame, frame.view, Step::Solid);
    ground(device, frame, false);
    paint(device, frame);
    if !covered {
        device.set_step(Step::Sky);
        device.draw_sky();
    }
    walk(device, frame, frame.view, Step::Water);
    walk(device, frame, frame.view, Step::Veil);
    walk(device, frame, frame.view, Step::Tint);
    walk(device, frame, frame.view, Step::Glass);
    if target != Target::Mirror {
        for cloud in frame.clouds() {
            device.draw_splats(&cloud);
        }
    }
    for (picture, place, opacity) in frame.boards() {
        device.draw_board(picture, place, opacity);
    }
    particles(device, frame);
    device.end_target();
    Ok(())
}

fn particles<B: Backend>(device: &mut B, frame: &Frame<B>) {
    if let Some((specks, kinds, count)) = frame.particles() {
        device.set_step(Step::Particles);
        device.draw_particles(specks, kinds, count);
        if let Some((specks, kinds, count)) = frame.trails() {
            device.draw_trails(specks, kinds, count);
        }
    }
}

fn ground<B: Backend>(device: &mut B, frame: &Frame<B>, far: bool) -> bool {
    let Some(soil) = frame.soil else {
        return false;
    };
    device.set_step(Step::Solid);
    soil.draw(device, frame.eye, frame.matrix, far);
    device.end_ground(frame);
    true
}

fn paint<B: Backend>(device: &mut B, frame: &Frame<B>) {
    let mut started = false;
    for (paint, receivers) in frame.paints() {
        if !std::mem::replace(&mut started, true) {
            device.set_step(Step::Paint);
        }
        device.set_paint(frame, &paint);
        for instance in receivers {
            for part in frame.painted_parts(*instance) {
                device.draw_painted(frame, part, *instance);
            }
        }
    }
}

fn walk<B: Backend>(device: &mut B, frame: &Frame<B>, view: usize, step: Step) {
    device.set_step(step);
    let mut current = None;
    let mut material = None;
    for batch in frame.batches(view, step.layer()) {
        let part = batch.part;
        if step == Step::Early && (part.look.cutout || part.thin) {
            continue;
        }
        let look = step.look(part.look);
        if current != Some(look) {
            current = Some(look);
            device.set_look(step, look);
        }
        let textured = !step.depth_only() || look.cutout;
        if textured && material != Some(part.material) {
            material = Some(part.material);
            device.set_material(frame, step, part.material);
        }
        device.draw_batch(frame, step, &batch);
    }
}
