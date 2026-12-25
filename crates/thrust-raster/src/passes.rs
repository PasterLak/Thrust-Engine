use crate::backend::{Backend, Frame, Layer, Look};
use thrust_core::Result;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    Shadow(usize),
    Scene,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Shadow(usize),
    Early,
    Solid,
    Sky,
    Water,
    Veil,
}

impl Step {
    pub fn depth_only(self) -> bool {
        matches!(self, Self::Shadow(_) | Self::Early)
    }

    fn layer(self) -> Layer {
        match self {
            Self::Water => Layer::Water,
            Self::Veil => Layer::Veil,
            _ => Layer::Solid,
        }
    }

    fn look(self, look: Look) -> Look {
        Look {
            bumpy: look.bumpy && !self.depth_only(),
            layered: look.layered && !self.depth_only(),
            ..look
        }
    }
}

pub(crate) fn draw<B: Backend>(device: &mut B, frame: &Frame<B>, early: bool) -> Result<()> {
    device.begin_drawing(frame);
    for (layer, view) in frame.shadows() {
        device.begin_target(frame, Target::Shadow(layer))?;
        walk(device, frame, view, Step::Shadow(layer));
        device.end_target();
    }
    device.begin_target(frame, Target::Scene)?;
    if early && !device.limits().hides_covered {
        walk(device, frame, 0, Step::Early);
    }
    walk(device, frame, 0, Step::Solid);
    device.set_step(Step::Sky);
    device.draw_sky();
    walk(device, frame, 0, Step::Water);
    walk(device, frame, 0, Step::Veil);
    for (picture, place, opacity) in frame.boards() {
        device.draw_board(picture, place, opacity);
    }
    device.end_target();
    device.end_drawing()
}

fn walk<B: Backend>(device: &mut B, frame: &Frame<B>, view: usize, step: Step) {
    device.set_step(step);
    let mut current = None;
    let mut material = None;
    for batch in frame.batches(view, step.layer()) {
        let part = batch.part;
        if step == Step::Early && part.look.cutout {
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
