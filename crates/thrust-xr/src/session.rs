use crate::drawing::{Apart, Drawing};
use crate::hands::{Hands, Side};
use crate::{Head, Headset, eye, failed};
use openxr as xr;
use std::mem::MaybeUninit;
use thrust_core::math::Vec2;
use thrust_core::{Error, Pose, Result};
use thrust_gpu::{Gpu, GpuConfig, HostImage};

const STEREO: xr::ViewConfigurationType = xr::ViewConfigurationType::PRIMARY_STEREO;
const HEAD_HEIGHT: f32 = 1.6;
const LONGEST_STEP: f32 = 0.1;
const IDLE: std::time::Duration = std::time::Duration::from_millis(10);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Idle,
    Running,
    Focused,
    Ended,
}

pub struct Frame<T = HostImage> {
    pub head: Head,
    pub targets: [T; 2],
    pub period: f32,
    display: xr::Time,
    views: [xr::sys::View; 2],
}

pub struct Session<D: Drawing = Gpu> {
    hands: Hands,
    images: Vec<[D::Target; 2]>,
    swapchain: xr::Swapchain<D::Graphics>,
    space: xr::Space,
    stream: xr::FrameStream<D::Graphics>,
    waiter: xr::FrameWaiter,
    raw: xr::Session<xr::AnyGraphics>,
    headset: Headset,
    events: Box<xr::EventDataBuffer>,
    phase: Phase,
    open: Option<xr::Time>,
    first: Option<xr::Time>,
    last: Option<xr::Time>,
    owner: D,
}

impl Session<Gpu> {
    pub(crate) fn new(mut headset: Headset, config: GpuConfig) -> Result<Self> {
        let (gpu, binding) = hosted(&mut headset, config)?;
        Self::open(headset, gpu, &binding)
    }

    pub fn gpu(&mut self) -> &mut Gpu {
        &mut self.owner
    }
}

impl Session<Apart> {
    pub(crate) fn apart(mut headset: Headset, config: GpuConfig) -> Result<(Self, Gpu)> {
        let (gpu, binding) = hosted(&mut headset, config)?;
        Ok((Self::open(headset, Apart, &binding)?, gpu))
    }
}

fn hosted(headset: &mut Headset, config: GpuConfig) -> Result<(Gpu, xr::vulkan::SessionCreateInfo)> {
    headset.check_vulkan()?;
    let gpu = Gpu::hosted(config, headset)?;
    let native = gpu.native();
    let binding = xr::vulkan::SessionCreateInfo {
        instance: native.instance,
        physical_device: native.physical,
        device: native.device,
        queue_family_index: native.family,
        queue_index: 0,
    };
    Ok((gpu, binding))
}

impl<D: Drawing> Session<D> {
    pub(crate) fn open(
        headset: Headset,
        owner: D,
        binding: &<D::Graphics as xr::Graphics>::SessionCreateInfo,
    ) -> Result<Self> {
        let (raw, waiter, stream) = unsafe {
            headset
                .instance
                .create_session::<D::Graphics>(headset.system, binding)
        }
        .map_err(failed("create session"))?;
        let formats = raw.enumerate_swapchain_formats().map_err(failed("formats"))?;
        if !formats.contains(&D::SRGB) {
            return Err(Error::new("xr.format", "the headset takes no 8-bit sRGB images"));
        }
        let [width, height] = headset.eye_size;
        let swapchain = raw
            .create_swapchain(&xr::SwapchainCreateInfo {
                create_flags: xr::SwapchainCreateFlags::EMPTY,
                usage_flags: xr::SwapchainUsageFlags::TRANSFER_DST
                    | xr::SwapchainUsageFlags::COLOR_ATTACHMENT,
                format: D::SRGB,
                sample_count: 1,
                width,
                height,
                face_count: 1,
                array_size: 2,
                mip_count: 1,
            })
            .map_err(failed("create eye images"))?;
        let images = swapchain
            .enumerate_images()
            .map_err(failed("list eye images"))?
            .into_iter()
            .map(|image| [0, 1].map(|layer| D::target(&image, layer, headset.eye_size)))
            .collect();
        let raw = raw.into_any_graphics();
        Ok(Self {
            hands: Hands::new(&headset, &raw)?,
            space: floor(&raw).map_err(failed("floor"))?,
            images,
            swapchain,
            stream,
            waiter,
            raw,
            headset,
            events: Box::new(xr::EventDataBuffer::new()),
            phase: Phase::Idle,
            open: None,
            first: None,
            last: None,
            owner,
        })
    }

    pub fn owner(&mut self) -> &mut D {
        &mut self.owner
    }

    pub fn headset(&self) -> &Headset {
        &self.headset
    }

    pub fn lens_outline(&self, eye: usize) -> Result<Vec<Vec2>> {
        if self.headset.instance.exts().khr_visibility_mask.is_none() {
            return Ok(Vec::new());
        }
        let shape = xr::VisibilityMaskTypeKHR::LINE_LOOP;
        let mask = self
            .raw
            .get_visibility_mask_khr(STEREO, eye as u32, shape)
            .map_err(failed("lens outline"))?;
        let corner = |index: &u32| mask.vertices.get(*index as usize);
        Ok(mask
            .indices
            .iter()
            .filter_map(corner)
            .map(|corner| Vec2::new(corner.x, corner.y))
            .collect())
    }

    pub fn sees_hands(&self) -> bool {
        self.hands.sees_hands()
    }

    pub fn rates(&self) -> Result<Vec<f32>> {
        if self.headset.instance.exts().fb_display_refresh_rate.is_none() {
            return Ok(Vec::new());
        }
        self.raw
            .enumerate_display_refresh_rates()
            .map_err(failed("list refresh rates"))
    }

    pub fn request_rate(&self, rate: f32) -> Result<()> {
        if self.headset.instance.exts().fb_display_refresh_rate.is_none() {
            return Ok(());
        }
        self.raw
            .request_display_refresh_rate(rate)
            .map_err(failed("change the refresh rate"))
    }

    pub fn poll(&mut self) -> Result<Phase> {
        while let Some(state) = self.next_state()? {
            match state {
                xr::SessionState::READY => {
                    self.raw.begin(STEREO).map_err(failed("begin session"))?;
                    self.phase = Phase::Running;
                }
                xr::SessionState::SYNCHRONIZED | xr::SessionState::VISIBLE => {
                    self.phase = Phase::Running;
                }
                xr::SessionState::FOCUSED => self.phase = Phase::Focused,
                xr::SessionState::STOPPING => {
                    self.close()?;
                    self.raw.end().map_err(failed("end session"))?;
                    self.phase = Phase::Idle;
                }
                xr::SessionState::EXITING | xr::SessionState::LOSS_PENDING => {
                    self.phase = Phase::Ended;
                }
                _ => {}
            }
        }
        Ok(self.phase)
    }

    fn next_state(&mut self) -> Result<Option<xr::SessionState>> {
        let instance = &self.headset.instance;
        let event = instance.poll_event(&mut self.events).map_err(failed("events"))?;
        Ok(event.map(|event| match event {
            xr::Event::SessionStateChanged(change) => change.state(),
            xr::Event::InstanceLossPending(_) => xr::SessionState::LOSS_PENDING,
            _ => xr::SessionState::UNKNOWN,
        }))
    }

    fn close(&mut self) -> Result<()> {
        let Some(display) = self.open.take() else {
            return Ok(());
        };
        self.owner.claim()?;
        self.swapchain.release_image().map_err(failed("release image"))?;
        self.skip(display)
    }

    pub fn leave(&self) -> Result<()> {
        match self.raw.request_exit() {
            Err(xr::sys::Result::ERROR_SESSION_NOT_RUNNING) => Ok(()),
            result => result.map_err(failed("leave")),
        }
    }

    pub fn wait(&mut self) -> Result<Option<Frame<D::Target>>> {
        self.close()?;
        if !matches!(self.phase, Phase::Running | Phase::Focused) {
            std::thread::sleep(IDLE);
            return Ok(None);
        }
        let state = self.waiter.wait().map_err(failed("wait for a frame"))?;
        self.stream.begin().map_err(failed("begin frame"))?;
        let display = state.predicted_display_time;
        let views = if state.should_render {
            self.locate(display)?
        } else {
            None
        };
        let Some(views) = views else {
            self.skip(display)?;
            return Ok(None);
        };
        let eyes = [eye(&views[0]), eye(&views[1])];
        let face = Pose {
            position: (eyes[0].pose.position + eyes[1].pose.position) * 0.5,
            rotation: eyes[0].pose.rotation,
        };
        let hands = self.hands.read(&self.raw, &self.space, display, face)?;
        self.owner.claim()?;
        let index = self.swapchain.acquire_image().map_err(failed("acquire image"))?;
        self.swapchain
            .wait_image(xr::Duration::INFINITE)
            .map_err(failed("wait for an image"))?;
        self.open = Some(display);
        let seconds = |from: Option<xr::Time>| {
            from.map(|from| ((display.as_nanos() - from.as_nanos()) as f64 / 1e9) as f32)
        };
        let period = state.predicted_display_period.as_nanos() as f32 / 1e9;
        let head = Head {
            time: seconds(self.first).unwrap_or(0.0),
            delta: seconds(self.last).unwrap_or(period).clamp(0.0, LONGEST_STEP),
            eyes,
            hands,
        };
        self.first.get_or_insert(display);
        self.last = Some(display);
        Ok(Some(Frame {
            head,
            targets: self.images[index as usize],
            period,
            display,
            views,
        }))
    }

    pub fn finish(&mut self, frame: Frame<D::Target>) -> Result<()> {
        if self.open.take() != Some(frame.display) {
            return Err(Error::new("xr.frame", "this frame is already over"));
        }
        self.owner.claim()?;
        self.swapchain.release_image().map_err(failed("release image"))?;
        let [width, height] = self.headset.eye_size.map(|side| side as i32);
        let rect = xr::Rect2Di {
            offset: xr::Offset2Di { x: 0, y: 0 },
            extent: xr::Extent2Di { width, height },
        };
        let view = |index: usize| {
            let image = xr::SwapchainSubImage::new()
                .swapchain(&self.swapchain)
                .image_array_index(index as u32)
                .image_rect(rect);
            xr::CompositionLayerProjectionView::new()
                .pose(frame.views[index].pose)
                .fov(frame.views[index].fov)
                .sub_image(image)
        };
        let views = [view(0), view(1)];
        let layer = xr::CompositionLayerProjection::new()
            .space(&self.space)
            .views(&views);
        self.stream
            .end(frame.display, self.headset.blend, &[&layer])
            .map_err(failed("end frame"))
    }

    pub fn pulse(&self, side: Side, strength: f32, seconds: f32) -> Result<()> {
        self.hands.pulse(&self.raw, side, strength, seconds)
    }

    fn skip(&mut self, display: xr::Time) -> Result<()> {
        self.stream
            .end(display, self.headset.blend, &[])
            .map_err(failed("skip frame"))
    }

    fn locate(&self, display: xr::Time) -> Result<Option<[xr::sys::View; 2]>> {
        let info = xr::sys::ViewLocateInfo {
            ty: xr::sys::ViewLocateInfo::TYPE,
            next: std::ptr::null(),
            view_configuration_type: STEREO,
            display_time: display,
            space: self.space.as_raw(),
        };
        let mut state = xr::sys::ViewState::out(std::ptr::null_mut());
        let mut views = [xr::sys::View::out(std::ptr::null_mut()); 2];
        let mut count = 0;
        let result = unsafe {
            (self.raw.instance().fp().locate_views)(
                self.raw.as_raw(),
                &info,
                state.as_mut_ptr(),
                2,
                &mut count,
                views.as_mut_ptr().cast(),
            )
        };
        if result.into_raw() < 0 {
            return Err(failed("locate eyes")(result));
        }
        let flags = unsafe { state.assume_init() }.view_state_flags;
        let needed = xr::ViewStateFlags::POSITION_VALID | xr::ViewStateFlags::ORIENTATION_VALID;
        let known = count == 2 && flags.contains(needed);
        Ok(known.then(|| views.map(|view| unsafe { MaybeUninit::assume_init(view) })))
    }
}

impl<D: Drawing> Drop for Session<D> {
    fn drop(&mut self) {
        self.owner.settle();
    }
}

fn floor(session: &xr::Session<xr::AnyGraphics>) -> xr::Result<xr::Space> {
    let known = session.enumerate_reference_spaces()?;
    if known.contains(&xr::ReferenceSpaceType::STAGE) {
        return session.create_reference_space(xr::ReferenceSpaceType::STAGE, xr::Posef::IDENTITY);
    }
    let mut below = xr::Posef::IDENTITY;
    below.position.y = -HEAD_HEIGHT;
    session.create_reference_space(xr::ReferenceSpaceType::LOCAL, below)
}
