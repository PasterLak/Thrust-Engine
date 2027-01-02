use super::projection::{parallel_projection, projection};
use super::reservoirs::Reservoirs;
use super::{Eyes, FRAME_COPIES, LIGHT_LIMIT, Renderer, View};
use crate::frame::FrameData;
use crate::shifting::move_frame;
use crate::sun::Environment;
use crate::targets::EyeImages;
use std::mem::swap;
use thrust_core::bytemuck::cast_slice;
use thrust_core::math::{Mat4, Vec3};
use thrust_core::{Error, Eye, Result};
use thrust_gpu::{BufferId, BufferKind, Commands, Gpu, ImageId};

#[derive(Clone, Copy)]
pub(crate) struct Camera {
    pub eye: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    pub forward: Vec3,
    pub center: [f32; 2],
    pub half: [f32; 2],
    pub order: u32,
    pub pane: u32,
    pub parallel: bool,
    pub panini: f32,
}

#[derive(Clone, Copy)]
pub(super) struct Moment {
    pub time: f32,
    pub delta: f32,
    pub reset: bool,
    pub debug: u32,
}

pub(super) struct SecondEye {
    pub exposure: BufferId,
    images: EyeImages,
    constants: [BufferId; FRAME_COPIES],
    volumes: [BufferId; FRAME_COPIES],
    reservoirs: Option<Reservoirs>,
    previous: Option<FrameData>,
    output: [u32; 2],
}

impl Camera {
    pub fn on_monitor(view: &View, roll: f32, panini: f32, output: [u32; 2]) -> Self {
        let aspect = output[0] as f32 / output[1] as f32;
        let tan_y = (view.vertical_fov * 0.5).tan();
        let level = view.forward.cross(Vec3::Y).normalize_or(Vec3::X);
        let (sin, cos) = roll.sin_cos();
        let right = level * cos + level.cross(view.forward) * sin;
        Self {
            eye: view.eye,
            right,
            up: right.cross(view.forward),
            forward: view.forward,
            center: [0.0; 2],
            half: [tan_y * aspect, tan_y],
            order: 0,
            pane: 0,
            parallel: false,
            panini,
        }
    }

    pub fn of_eye(eye: &Eye, index: usize) -> Self {
        Self {
            eye: eye.pose.position,
            right: eye.pose.right(),
            up: eye.pose.up(),
            forward: eye.pose.forward(),
            center: eye.fov.center(),
            half: eye.fov.half(),
            order: index as u32 + 1,
            pane: index as u32,
            parallel: false,
            panini: 0.0,
        }
    }

    pub fn projection(&self) -> Mat4 {
        let ([x, y], [across, down]) = (self.center, self.half);
        if self.parallel {
            return parallel_projection(self.eye, self.right / across, self.up / down);
        }
        projection(
            self.eye,
            (self.right - self.forward * x) / across,
            (self.up - self.forward * y) / down,
            self.forward,
        )
    }

    pub fn axis(&self) -> Vec3 {
        self.forward + self.right * self.center[0] + self.up * self.center[1]
    }
}

impl Moment {
    pub fn of(view: &View) -> Self {
        Self {
            time: view.time,
            delta: view.delta,
            reset: view.reset,
            debug: view.debug,
        }
    }
}

impl SecondEye {
    pub fn new(gpu: &mut Gpu, size: [u32; 2], volume_bytes: u64) -> Result<Self> {
        let mut pair = |bytes| -> Result<[BufferId; FRAME_COPIES]> {
            Ok([
                gpu.create_buffer(bytes, BufferKind::Upload)?,
                gpu.create_buffer(bytes, BufferKind::Upload)?,
            ])
        };
        Ok(Self {
            constants: pair(size_of::<FrameData>() as u64)?,
            volumes: pair(volume_bytes)?,
            exposure: first_exposure(gpu)?,
            images: EyeImages::new(gpu, size)?,
            reservoirs: None,
            previous: None,
            output: size,
        })
    }

    pub fn resize(&mut self, gpu: &mut Gpu, size: [u32; 2]) -> Result<()> {
        if size == self.output {
            return Ok(());
        }
        self.previous = None;
        self.output = size;
        self.images.resize(gpu, size)
    }

    pub fn constants(&self, slot: usize) -> BufferId {
        self.constants[slot]
    }

    pub fn held(&self, now: usize) -> [ImageId; 2] {
        [self.images.pairs(0)[now], self.images.pairs(1)[now]]
    }

    pub fn screen(&self) -> ImageId {
        self.images.screen
    }

    pub fn rest(&mut self, gpu: &mut Gpu, size: [u32; 2]) -> Result<()> {
        if let Some(own) = self.reservoirs.take() {
            for buffer in own.buffers {
                gpu.release_buffer(buffer)?;
            }
        }
        self.resize(gpu, size)
    }

    pub fn shift(&mut self, way: Vec3) {
        if let Some(previous) = &mut self.previous {
            move_frame(previous, way);
        }
    }

    pub fn forget(&mut self) {
        self.previous = None;
    }
}

impl Renderer {
    pub fn render_eyes<'a>(
        &mut self,
        gpu: &'a mut Gpu,
        view: &Eyes<'_>,
        environment: &Environment,
    ) -> Result<Commands<'a>> {
        let moment = Moment {
            time: view.time,
            delta: view.delta,
            reset: view.reset,
            debug: 0,
        };
        self.check_eyes()?;
        self.leave_panes(gpu)?;
        match view.eyes {
            [eye] => self.render_cameras(gpu, &[Camera::of_eye(eye, 0)], &moment, environment),
            [left, right] => {
                if self.second.is_none() {
                    self.second = Some(SecondEye::new(gpu, self.output, self.volumes.bytes())?);
                }
                self.ready_dlss_for_two_eyes(gpu)?;
                let cameras = [Camera::of_eye(left, 0), Camera::of_eye(right, 1)];
                self.render_cameras(gpu, &cameras, &moment, environment)
            }
            _ => Err(Error::new("render.eyes", "one or two eyes are supported")),
        }
    }

    pub fn eye_screen(&self, index: usize) -> ImageId {
        match &self.second {
            Some(second) if index == 1 => second.images.screen,
            _ => self.targets.screen,
        }
    }

    pub(super) fn shares_light(&self) -> bool {
        self.settings.shared_light && !self.settings.resampling && !self.composed
    }

    fn check_eyes(&self) -> Result<()> {
        let single = [
            (self.dlss_size.is_some() && !self.uses_dlss(), "FSR or XeSS"),
            (self.reconstructing(), "ray reconstruction"),
            (self.neural_size.is_some(), "neural rendering"),
            (self.paths.wanted, "path tracing"),
            (self.settings.paper_white.is_some(), "HDR output"),
        ];
        unusable(&single, "render.eyes", "is only available for a monitor")
    }

    pub(super) fn exchange_eyes(&mut self, index: usize) {
        let other = if self.composed {
            self.panes.get_mut(index)
        } else {
            self.second.as_mut()
        };
        if let Some(second) = other {
            swap(&mut self.output, &mut second.output);
            self.targets.exchange(&mut second.images);
            swap(&mut self.exposure, &mut second.exposure);
            swap(&mut self.constants, &mut second.constants);
            swap(&mut self.volumes.buffers, &mut second.volumes);
            swap(&mut self.reservoirs, &mut second.reservoirs);
            swap(&mut self.previous, &mut second.previous);
        }
    }

    pub(super) fn for_eye<T>(&mut self, index: usize, work: impl FnOnce(&mut Self) -> T) -> T {
        if index == 0 && !self.composed {
            return work(self);
        }
        self.exchange_eyes(index);
        let result = work(self);
        self.exchange_eyes(index);
        result
    }
}

pub(super) fn unusable(active: &[(bool, &str)], code: &'static str, reason: &str) -> Result<()> {
    match active.iter().find(|(active, _)| *active) {
        Some((_, name)) => Err(Error::new(code, format!("{name} {reason}"))),
        None => Ok(()),
    }
}

pub(super) fn first_exposure(gpu: &mut Gpu) -> Result<BufferId> {
    gpu.create_buffer_with(cast_slice(&[[1.0f32, 0.0, 0.0, 0.0]; LIGHT_LIMIT + 2]))
}
