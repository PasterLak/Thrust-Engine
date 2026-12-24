use super::reservoirs::Reservoirs;
use super::{FRAME_COPIES, LIGHT_LIMIT, Renderer, View};
use crate::frame::FrameData;
use crate::sun::Environment;
use crate::targets::EyeImages;
use std::mem::swap;
use thrust_core::bytemuck::cast_slice;
use thrust_core::math::Vec3;
use thrust_core::{Error, Eye, Result};
use thrust_gpu::{BufferId, BufferKind, Commands, Gpu, ImageId};

#[derive(Clone, Copy, Debug)]
pub struct Eyes<'a> {
    pub eyes: &'a [Eye],
    pub time: f32,
    pub delta: f32,
    pub reset: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Camera {
    pub eye: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    pub forward: Vec3,
    pub center: [f32; 2],
    pub half: [f32; 2],
    pub order: u32,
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
}

impl Camera {
    pub fn on_monitor(view: &View, output: [u32; 2]) -> Self {
        let aspect = output[0] as f32 / output[1] as f32;
        let tan_y = (view.vertical_fov * 0.5).tan();
        let right = view.forward.cross(Vec3::Y).normalize();
        Self {
            eye: view.eye,
            right,
            up: right.cross(view.forward),
            forward: view.forward,
            center: [0.0; 2],
            half: [tan_y * aspect, tan_y],
            order: 0,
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
        }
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
    fn new(gpu: &mut Gpu, size: [u32; 2], volume_bytes: u64) -> Result<Self> {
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
        })
    }

    pub fn resize(&mut self, gpu: &mut Gpu, size: [u32; 2]) -> Result<()> {
        self.previous = None;
        self.images.resize(gpu, size)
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
        match view.eyes {
            [eye] => self.render_cameras(gpu, &[Camera::of_eye(eye, 0)], &moment, environment),
            [left, right] => {
                if self.second.is_none() {
                    self.second = Some(SecondEye::new(gpu, self.output, self.volumes.bytes())?);
                }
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

    fn check_eyes(&self) -> Result<()> {
        let single = [
            (self.dlss_size.is_some(), "DLSS"),
            (self.neural_size.is_some(), "neural rendering"),
            (self.paths.wanted, "path tracing"),
            (self.settings.paper_white.is_some(), "HDR output"),
        ];
        match single.iter().find(|(active, _)| *active) {
            Some((_, name)) => Err(Error::new(
                "render.eyes",
                format!("{name} is only available for a monitor"),
            )),
            None => Ok(()),
        }
    }

    pub(super) fn exchange_eyes(&mut self) {
        if let Some(second) = &mut self.second {
            self.targets.exchange(&mut second.images);
            swap(&mut self.exposure, &mut second.exposure);
            swap(&mut self.constants, &mut second.constants);
            swap(&mut self.volumes.buffers, &mut second.volumes);
            swap(&mut self.reservoirs, &mut second.reservoirs);
            swap(&mut self.previous, &mut second.previous);
        }
    }

    pub(super) fn for_eye<T>(&mut self, index: usize, work: impl FnOnce(&mut Self) -> T) -> T {
        if index == 0 {
            return work(self);
        }
        self.exchange_eyes();
        let result = work(self);
        self.exchange_eyes();
        result
    }
}

pub(super) fn first_exposure(gpu: &mut Gpu) -> Result<BufferId> {
    gpu.create_buffer_with(cast_slice(&[[1.0f32, 0.0, 0.0, 0.0]; LIGHT_LIMIT + 2]))
}
