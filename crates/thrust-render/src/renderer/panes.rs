use super::eyes::{Camera, Moment, SecondEye};
use super::passes::{Declaring, image};
use super::shaders::Shader;
use super::{Renderer, panini, unusable};
use crate::frame::{FrameData, PushData};
use crate::sun::Environment;
use thrust_core::math::Vec3;
use thrust_core::{Error, Result};
use thrust_gpu::{Commands, Gpu, ImageId, Usage};
use thrust_scene::MaterialId;

pub const MAX_PANES: usize = 4;
const SMALLEST: u32 = 128;
const RESTING: [u32; 2] = [SMALLEST; 2];
const CLEAR: u32 = 0;
const PLACE: u32 = 1;
const COVER: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lens {
    Perspective { vertical_fov: f32 },
    Orthographic { height: f32 },
    Panini { vertical_fov: f32, strength: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pane {
    pub eye: Vec3,
    pub forward: Vec3,
    pub up: Vec3,
    pub lens: Lens,
    pub size: [u32; 2],
    pub corner: Option<[u32; 2]>,
}

#[derive(Clone, Copy, Debug)]
pub struct Panes<'a> {
    pub panes: &'a [Pane],
    pub time: f32,
    pub delta: f32,
    pub reset: bool,
}

impl Pane {
    pub(super) fn camera(&self, index: usize) -> Camera {
        let forward = self.forward.normalize();
        let right = forward.cross(self.up).normalize();
        let (parallel, down, panini) = match self.lens {
            Lens::Perspective { vertical_fov } => (false, (vertical_fov * 0.5).tan(), 0.0),
            Lens::Orthographic { height } => (true, height * 0.5, 0.0),
            Lens::Panini {
                vertical_fov,
                strength,
            } => (false, (vertical_fov * 0.5).tan(), strength),
        };
        Camera {
            eye: self.eye,
            right,
            up: right.cross(forward),
            forward,
            center: [0.0; 2],
            half: [down * self.size[0] as f32 / self.size[1] as f32, down],
            order: 0,
            pane: index as u32,
            parallel,
            panini,
        }
    }

    pub(super) fn check(&self, output: [u32; 2]) -> Result<()> {
        let corner = self.corner.unwrap_or_default();
        let fits = |axis: usize| corner[axis].saturating_add(self.size[axis]) <= output[axis];
        if self.size.iter().any(|side| *side < SMALLEST) {
            return Err(bad("a pane needs at least 128 pixels on each side"));
        }
        if !fits(0) || !fits(1) {
            return Err(bad("a pane has to lie inside the output of the renderer"));
        }
        let open = match self.lens {
            Lens::Perspective { vertical_fov } => vertical_fov > 0.0 && vertical_fov < std::f32::consts::PI,
            Lens::Orthographic { height } => height > 0.0 && height.is_finite(),
            Lens::Panini { vertical_fov, .. } => {
                let sane = vertical_fov > 0.0 && vertical_fov < std::f32::consts::PI;
                sane && panini::fits(&self.camera(0))
            }
        };
        if !open {
            return Err(bad(
                "a lens needs a field of view below 180 degrees both ways or a height",
            ));
        }
        let across = self
            .forward
            .normalize_or_zero()
            .cross(self.up.normalize_or_zero());
        if across.length() < 1e-3 {
            return Err(bad("forward and up of a pane must differ"));
        }
        Ok(())
    }
}

impl Renderer {
    pub fn render_panes<'a>(
        &mut self,
        gpu: &'a mut Gpu,
        view: &Panes<'_>,
        environment: &Environment,
    ) -> Result<Commands<'a>> {
        self.check_panes(view.panes)?;
        self.ready_panes(gpu, view.panes.len())?;
        self.enter_panes(gpu)?;
        for (index, state) in self.panes.iter_mut().enumerate() {
            match view.panes.get(index) {
                Some(pane) => state.resize(gpu, pane.size)?,
                None => state.rest(gpu, RESTING)?,
            }
        }
        let first = view.panes[0];
        let mut cameras = [first.camera(0); MAX_PANES];
        self.watchers = [[0.0; 4]; MAX_PANES - 1];
        for (index, pane) in view.panes.iter().enumerate() {
            cameras[index] = pane.camera(index);
            self.corners[index] = pane.corner;
            if index > 0 {
                self.watchers[index - 1] = pane.eye.extend(1.0).to_array();
            }
        }
        let moment = Moment {
            time: view.time,
            delta: view.delta,
            reset: view.reset,
            debug: 0,
        };
        self.render_cameras(gpu, &cameras[..view.panes.len()], &moment, environment)
    }

    pub fn pane_screen(&self, index: usize) -> Option<ImageId> {
        self.panes.get(index).map(SecondEye::screen)
    }

    pub fn show_pane(&mut self, gpu: &mut Gpu, material: MaterialId, pane: Option<usize>) -> Result<()> {
        let screen = match pane {
            Some(index) if index >= MAX_PANES => return Err(bad("there are at most 4 panes")),
            Some(index) => {
                self.ready_panes(gpu, index + 1)?;
                self.pane_screen(index)
            }
            None => None,
        };
        let scene = self.scene.as_mut();
        let scene = scene.ok_or_else(|| Error::new("render.no_scene", "load a scene first"))?;
        scene.textures.show(material.0, screen)
    }

    pub(super) fn leave_panes(&mut self, gpu: &mut Gpu) -> Result<()> {
        if !self.composed {
            return Ok(());
        }
        self.composed = false;
        self.previous = None;
        self.restart = true;
        self.watchers = [[0.0; 4]; MAX_PANES - 1];
        for state in &mut self.panes {
            state.rest(gpu, RESTING)?;
        }
        self.targets.resize_history(gpu, self.output)
    }

    pub(super) fn declare_panes(
        &self,
        declaring: &mut Declaring<'_>,
        frames: &[FrameData],
        addresses: &[u64],
    ) {
        if !self.composed {
            return;
        }
        let screen = self.targets.screen;
        let push = PushData {
            frame: addresses[0],
            source: 0,
            target: screen.slot(),
            step_size: 0,
            filter_shadow: CLEAR,
        };
        let whole = self.output.map(|side| side.div_ceil(8));
        let covered = self.corners[..frames.len()]
            .iter()
            .zip(frames)
            .any(|(corner, data)| *corner == Some([0; 2]) && data.output_size == self.output);
        if !covered {
            declaring
                .compute("panes", Shader::Panes, push, whole)
                .writes(Usage::Compute, &[image(screen)]);
        }
        for (index, data) in frames.iter().enumerate() {
            let (Some(corner), Some(source)) = (self.corners[index], self.pane_screen(index)) else {
                continue;
            };
            let push = PushData {
                frame: addresses[index],
                source: source.slot(),
                step_size: pair(corner),
                filter_shadow: PLACE,
                ..push
            };
            let groups = data.output_size.map(|side| side.div_ceil(8));
            declaring
                .compute("panes", Shader::Panes, push, groups)
                .reads(Usage::Compute, &[image(source)])
                .writes(Usage::Compute, &[image(screen)]);
        }
        if let Some((_, size)) = self.overlay.filter(|_| self.overlay_visible) {
            let push = PushData {
                source: pair(self.output),
                step_size: pair(size),
                filter_shadow: COVER,
                ..push
            };
            declaring
                .compute("panes", Shader::Panes, push, whole)
                .writes(Usage::Compute, &[image(screen)]);
        }
    }

    fn enter_panes(&mut self, gpu: &mut Gpu) -> Result<()> {
        if self.composed {
            return Ok(());
        }
        self.composed = true;
        self.previous = None;
        if let Some(own) = self.reservoirs.take() {
            for buffer in own.buffers {
                gpu.release_buffer(buffer)?;
            }
        }
        self.targets.resize_history(gpu, RESTING)
    }

    fn ready_panes(&mut self, gpu: &mut Gpu, count: usize) -> Result<()> {
        while self.panes.len() < count {
            self.panes
                .push(SecondEye::new(gpu, RESTING, self.volumes.bytes())?);
        }
        Ok(())
    }

    fn check_panes(&self, panes: &[Pane]) -> Result<()> {
        if panes.is_empty() || panes.len() > MAX_PANES {
            return Err(bad("between 1 and 4 panes can be drawn"));
        }
        let single = [
            (self.confined(), "the studio"),
            (self.dlss_size.is_some(), "a vendor upscaler"),
            (self.neural_size.is_some(), "neural rendering"),
            (
                self.paths.wanted && panes.len() > 1,
                "path tracing of several panes",
            ),
            (self.settings.paper_white.is_some(), "HDR output"),
        ];
        unusable(&single, "render.panes", "is not available with panes")?;
        panes.iter().try_for_each(|pane| pane.check(self.output))
    }
}

fn bad(reason: &str) -> Error {
    Error::new("render.panes", reason)
}

fn pair([low, high]: [u32; 2]) -> u32 {
    low | high << 16
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map() -> Pane {
        Pane {
            eye: Vec3::Y * 50.0,
            forward: Vec3::NEG_Y,
            up: Vec3::NEG_Z,
            lens: Lens::Orthographic { height: 20.0 },
            size: [400, 200],
            corner: Some([10, 20]),
        }
    }

    #[test]
    fn a_map_looks_straight_down_with_north_ahead() {
        let camera = map().camera(1);
        assert!(camera.parallel && camera.pane == 1);
        assert_eq!((camera.right, camera.up), (Vec3::X, Vec3::NEG_Z));
        assert_eq!(camera.half, [20.0, 10.0]);
        let clip = camera.projection() * Vec3::new(20.0, 3.0, -10.0).extend(1.0);
        assert_eq!((clip.x, clip.y, clip.w), (1.0, 1.0, 1.0));
    }

    #[test]
    fn a_pane_outside_the_output_or_without_a_lens_is_refused() {
        assert!(map().check([410, 220]).is_ok());
        assert!(map().check([409, 220]).is_err());
        let flat = Pane { up: Vec3::Y, ..map() };
        assert!(flat.check([410, 220]).is_err());
        let closed = Pane {
            lens: Lens::Orthographic { height: 0.0 },
            ..map()
        };
        let tiny = Pane {
            size: [400, 127],
            ..map()
        };
        assert!(tiny.check([410, 220]).is_err());
        assert!(closed.check([410, 220]).is_err());
    }
}
