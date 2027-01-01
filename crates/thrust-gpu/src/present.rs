use crate::commands::Commands;
use crate::context::Context;
use crate::device::Gpu;
use crate::failed;
use crate::latency::{Latency, LowLatency, Planner, PresentRecord, SLOWEST, sleep_until};
use crate::presenter::{Job, Picture, Presenter};
use crate::reflex::Reflex;
use crate::resources::{ImageId, color_layer, color_range};
use crate::swapchain::{ChainDesc, Pacing, Swapchain, wide_range_format};
use crate::watch::{Pending, Watch};
use ash::vk;
use std::sync::Arc;
use std::time::{Duration, Instant};
use thrust_core::{Error, Result};

const NOTICED: Duration = Duration::from_micros(50);

pub(crate) struct Pacer {
    pub generated: Option<ImageId>,
    pacing: Pacing,
    latency: Latency,
    planner: Planner,
    watching: bool,
    watch: Option<Watch>,
    reflex: Option<Reflex>,
    presenter: Option<Presenter>,
    extra: [vk::Semaphore; 2],
    id: u64,
}

impl Default for Pacer {
    fn default() -> Self {
        Self {
            generated: None,
            pacing: Pacing::default(),
            latency: Latency::default(),
            planner: Planner::new(Instant::now()),
            watching: false,
            watch: None,
            reflex: None,
            presenter: None,
            extra: [vk::Semaphore::null(); 2],
            id: 0,
        }
    }
}

impl Pacer {
    pub fn drain(&self) {
        if let Some(presenter) = &self.presenter {
            presenter.drain();
        }
    }

    pub fn note_ticks(&mut self, ticks: &[u64], period: f32) {
        let first = ticks.iter().min().copied().unwrap_or(0);
        let last = ticks.iter().max().copied().unwrap_or(0);
        self.planner.note_gpu((last - first) as f32 * period / 1000.0);
    }

    fn paces(&self) -> bool {
        self.latency.mode != LowLatency::Off || (self.presenter.is_some() && self.pacing == Pacing::Steady)
    }

    fn wants_watch(&self) -> bool {
        self.watching || (self.pacing == Pacing::Steady && self.paces())
    }

    fn display_keeps_up(&self) -> bool {
        self.pacing != Pacing::Steady
            || self
                .watch
                .as_ref()
                .and_then(Watch::refresh)
                .is_some_and(|refresh| refresh * 2.0 < SLOWEST)
    }

    fn stop_presenter(&mut self, context: &Context) {
        if let Some(presenter) = self.presenter.take() {
            presenter.drain();
            presenter.destroy(context);
        }
        for semaphore in &mut self.extra {
            unsafe { context.device.destroy_semaphore(*semaphore, None) };
            *semaphore = vk::Semaphore::null();
        }
    }

    pub fn close(&mut self, context: &Context) {
        self.stop_presenter(context);
        self.watch = None;
        if let Some(reflex) = self.reflex.take() {
            reflex.destroy(context);
        }
    }
}

impl Gpu {
    pub fn set_pacing(&mut self, pacing: Pacing) -> Result<()> {
        if std::mem::replace(&mut self.pacer.pacing, pacing) == pacing {
            return Ok(());
        }
        self.arrange_pacing()
    }

    pub fn latency(&self) -> Latency {
        self.pacer.latency
    }

    pub fn set_latency(&mut self, latency: Latency) -> Result<()> {
        if std::mem::replace(&mut self.pacer.latency, latency) == latency {
            return Ok(());
        }
        self.arrange_pacing()
    }

    pub fn watch_presents(&mut self, wanted: bool) -> Result<bool> {
        self.pacer.watching = wanted && self.context.present_wait.is_some();
        self.arrange_pacing()?;
        Ok(self.pacer.watching)
    }

    pub fn take_presents(&mut self, records: &mut Vec<PresentRecord>) {
        if let Some(watch) = &self.pacer.watch {
            watch.take(records);
        }
    }

    pub fn has_vendor_pacing(&self) -> bool {
        self.pacer.reflex.is_some()
    }

    pub fn set_generation(&mut self, wanted: bool) -> Result<()> {
        if wanted == self.pacer.presenter.is_some() || self.context.surface == vk::SurfaceKHR::null() {
            return Ok(());
        }
        self.wait_idle()?;
        self.pacer.stop_presenter(&self.context);
        if wanted {
            let queue = self.context.show_queue.ok_or_else(|| {
                Error::new(
                    "gpu.frame_generation",
                    "needs a second queue, which this GPU does not have",
                )
            })?;
            let info = vk::SemaphoreCreateInfo::default();
            for semaphore in &mut self.pacer.extra {
                *semaphore = unsafe { self.context.device.create_semaphore(&info, None) }
                    .map_err(failed("create semaphore"))?;
            }
            self.pacer.presenter = Some(Presenter::new(&self.context, queue)?);
        }
        self.arrange_pacing()
    }

    pub fn may_generate(&mut self) -> bool {
        self.context.surface == vk::SurfaceKHR::null()
            || (self.pacer.presenter.is_some()
                && self.pacer.display_keeps_up()
                && self.pacer.planner.may_generate())
    }

    fn arrange_pacing(&mut self) -> Result<()> {
        self.wait_idle()?;
        let pacer = &mut self.pacer;
        match (&pacer.watch, &self.context.present_wait) {
            (None, Some(waiter)) if pacer.wants_watch() => pacer.watch = Some(Watch::new(waiter.clone())?),
            (Some(_), _) if !pacer.wants_watch() => pacer.watch = None,
            _ => {}
        }
        let queued = pacer.pacing == Pacing::Steady && self.context.present_wait.is_some();
        let vendor = pacer.paces() && pacer.latency.vendor && !queued && pacer.presenter.is_none();
        match (&self.context.low_latency, pacer.reflex.is_some()) {
            (Some(loader), false) if vendor => {
                pacer.reflex = Some(Reflex::new(&self.context, loader.clone())?);
            }
            (_, true) if !vendor => {
                if let Some(reflex) = pacer.reflex.take() {
                    reflex.destroy(&self.context);
                }
            }
            _ => {}
        }
        match &self.swapchain {
            Some(chain) => self.recreate_swapchain([chain.extent.width, chain.extent.height]),
            None => Ok(()),
        }
    }

    pub(crate) fn await_slot(&mut self) -> Result<bool> {
        let start = Instant::now();
        let fence = self.frames[self.frame].fence;
        unsafe { self.context.device.wait_for_fences(&[fence], true, u64::MAX) }
            .map_err(self.lost("wait for frame"))?;
        let waited = start.elapsed();
        self.pacer.planner.note_blocked(waited);
        Ok(waited > NOTICED)
    }

    fn await_input(&mut self) -> Result<()> {
        let limit = self.pacer.planner.limit(self.pacer.latency.frame_limit);
        if !self.pacer.paces() {
            if let Some(limit) = limit {
                sleep_until(limit);
            }
        } else if let (Some(reflex), Some(chain)) = (&mut self.pacer.reflex, &self.swapchain) {
            reflex.sleep(&self.context.device, chain.raw)?;
            type Marker = vk::LatencyMarkerNV;
            let next = self.pacer.id + 1;
            reflex.mark(chain.raw, next, &[Marker::SIMULATION_START, Marker::INPUT_SAMPLE]);
        } else {
            let waited = self.await_slot()?;
            let pacer = &mut self.pacer;
            let mut target = pacer.planner.after_gpu(Instant::now(), waited);
            let queued = if pacer.presenter.is_some() { 2 } else { 1 };
            let oldest = pacer.id.saturating_sub(queued);
            let steady = pacer.watch.as_ref().filter(|_| pacer.pacing == Pacing::Steady);
            if let Some(shown) = steady.and_then(|watch| watch.await_shown(oldest))
                && let Some(refresh) = pacer.planner.after_refresh(shown, pacer.id)
            {
                target = target.max(refresh);
            }
            sleep_until(limit.map_or(target, |limit| target.max(limit)));
        }
        self.pacer.planner.read_input(Instant::now());
        Ok(())
    }

    fn acquire(&mut self, signal: vk::Semaphore) -> Result<Option<u32>> {
        let start = Instant::now();
        let shared = self.pacer.presenter.is_some();
        let index = match &self.swapchain {
            Some(chain) => chain.acquire(signal, shared)?,
            None => None,
        };
        self.pacer.planner.note_blocked(start.elapsed());
        Ok(index)
    }

    pub fn set_wide_range(&mut self, wanted: bool) -> Result<bool> {
        let granted = wanted && wide_range_format(&self.context)?.is_some();
        if granted != self.wide_range {
            self.wide_range = granted;
            if let Some(chain) = &self.swapchain {
                self.recreate_swapchain([chain.extent.width, chain.extent.height])?;
            }
        }
        Ok(granted)
    }

    fn ensure_swapchain(&mut self, size: [u32; 2]) -> Result<()> {
        let fits = self
            .swapchain
            .as_ref()
            .is_some_and(|chain| [chain.extent.width, chain.extent.height] == size && !chain.is_stale());
        if fits {
            Ok(())
        } else {
            self.recreate_swapchain(size)
        }
    }

    fn recreate_swapchain(&mut self, size: [u32; 2]) -> Result<()> {
        self.wait_idle()?;
        if let Some(watch) = &self.pacer.watch {
            watch.flush();
        }
        let old = self.swapchain.take();
        let desc = ChainDesc {
            size,
            wide: self.wide_range,
            pacing: self.pacer.pacing,
            vendor_latency: self.pacer.reflex.is_some(),
            generates: self.pacer.presenter.is_some(),
        };
        let new = Swapchain::new(&self.context, desc, old.as_deref());
        if let Some(old) = old {
            old.destroy(&self.context);
        }
        self.swapchain = new?.map(Arc::new);
        if let (Some(reflex), Some(chain)) = (&self.pacer.reflex, &self.swapchain) {
            reflex.configure(chain.raw, &self.pacer.latency)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Shot {
    source: ImageId,
    acquired: vk::Semaphore,
    index: u32,
}

impl Commands<'_> {
    pub fn submit_and_present(self, source: ImageId, size: [u32; 2]) -> Result<()> {
        if size.contains(&0) {
            return self.submit();
        }
        let gpu = self.gpu;
        let raw = self.raw;
        let generated = gpu.pacer.generated.take();
        let acquired = gpu.frames[gpu.frame].acquired;
        gpu.ensure_swapchain(size)?;
        let mut index = gpu.acquire(acquired)?;
        if index.is_none() && gpu.swapchain.is_some() {
            gpu.recreate_swapchain(size)?;
            index = gpu.acquire(acquired)?;
        }
        let Some(index) = index else {
            return Commands { gpu, raw }.submit();
        };
        let mut shots = [Shot {
            source,
            acquired,
            index,
        }; 2];
        let mut count = 1;
        if let Some(generated) = generated.filter(|_| gpu.pacer.presenter.is_some()) {
            let extra = gpu.pacer.extra[gpu.frame];
            if let Some(index) = gpu.acquire(extra)? {
                shots[0].source = generated;
                shots[1].acquired = extra;
                shots[1].index = index;
                count = 2;
            }
        }
        let Some(chain) = gpu.swapchain.clone() else {
            return Commands { gpu, raw }.submit();
        };
        let commands = Commands { gpu, raw };
        commands.full_barrier();
        for shot in &shots[..count] {
            commands.blit_to_screen(shot.source, chain.images[shot.index as usize], chain.extent);
        }
        commands.send(&chain, &shots[..count])
    }

    fn send(self, chain: &Arc<Swapchain>, shots: &[Shot]) -> Result<()> {
        type Marker = vk::LatencyMarkerNV;
        let gpu = self.gpu;
        let bound = gpu.take_bound();
        let (device, queue) = (&gpu.context.device, gpu.context.queue);
        let pacer = &mut gpu.pacer;
        unsafe { device.end_command_buffer(self.raw) }.map_err(failed("end commands"))?;
        let count = shots.len();
        let first = pacer.id + 1;
        pacer.id += count as u64;
        let last = pacer.id;
        let mark = |reflex: &Option<Reflex>, markers: &[Marker]| {
            if let Some(reflex) = reflex {
                reflex.mark(chain.raw, last, markers);
            }
        };
        mark(
            &pacer.reflex,
            &[Marker::SIMULATION_END, Marker::RENDERSUBMIT_START],
        );
        let raw = [self.raw];
        let mut waits = [vk::Semaphore::null(); 3];
        let mut stages = [vk::PipelineStageFlags::TRANSFER; 3];
        let mut signals = [vk::Semaphore::null(); 3];
        for (place, shot) in shots.iter().enumerate() {
            waits[place] = shot.acquired;
            signals[place] = chain.rendered[shot.index as usize];
        }
        waits[count] = bound.unwrap_or_default();
        stages[count] = vk::PipelineStageFlags::ALL_COMMANDS;
        let wait_count = count + usize::from(bound.is_some());
        let mut signal_count = count;
        let mut values = [0; 3];
        if let Some(presenter) = &mut pacer.presenter {
            presenter.value += 1;
            signals[count] = presenter.done;
            values[count] = presenter.value;
            signal_count += 1;
        }
        let mut timeline =
            vk::TimelineSemaphoreSubmitInfo::default().signal_semaphore_values(&values[..signal_count]);
        let mut named = vk::LatencySubmissionPresentIdNV::default().present_id(last);
        let mut submit = vk::SubmitInfo::default()
            .command_buffers(&raw)
            .wait_semaphores(&waits[..wait_count])
            .wait_dst_stage_mask(&stages[..wait_count])
            .signal_semaphores(&signals[..signal_count]);
        if pacer.presenter.is_some() {
            submit = submit.push_next(&mut timeline);
        }
        if pacer.reflex.is_some() {
            submit = submit.push_next(&mut named);
        }
        let fence = gpu.frames[gpu.frame].fence;
        unsafe {
            device.reset_fences(&[fence]).map_err(failed("reset fence"))?;
            device
                .queue_submit(queue, &[submit], fence)
                .map_err(gpu.refused("submit frame"))?;
        }
        gpu.frame = (gpu.frame + 1) % gpu.frames.len();
        let pacer = &mut gpu.pacer;
        pacer.planner.note_submit(Instant::now());
        mark(&pacer.reflex, &[Marker::RENDERSUBMIT_END]);
        let input = pacer.planner.input();
        let watch = pacer.watch.as_ref().map(Watch::handle);
        if let Some(presenter) = &pacer.presenter {
            let picture = |place: usize| Picture {
                index: shots[place].index,
                id: first + place as u64,
            };
            presenter.push(Job {
                chain: chain.clone(),
                generated: (count == 2).then(|| picture(0)),
                real: picture(count - 1),
                done: presenter.value,
                input,
                interval: pacer.planner.interval(),
                watch,
            })?;
        } else {
            let id = gpu.context.present_wait.is_some().then_some(last);
            let id = id.filter(|_| watch.is_some() || pacer.reflex.is_some());
            mark(&pacer.reflex, &[Marker::PRESENT_START]);
            chain.present(queue, shots[0].index, id)?;
            mark(&pacer.reflex, &[Marker::PRESENT_END]);
            if let Some(watch) = watch {
                watch.expect(Pending {
                    chain: chain.raw,
                    id: last,
                    input,
                    generated: false,
                });
            }
        }
        if chain.is_stale() {
            let size = [chain.extent.width, chain.extent.height];
            gpu.recreate_swapchain(size)?;
        }
        gpu.await_input()
    }

    fn blit_to_screen(&self, source: ImageId, target: vk::Image, extent: vk::Extent2D) {
        let image = &self.gpu.images[source.0 as usize];
        let device = &self.gpu.context.device;
        let transition = |old, new, source_access, target_stage, target_access| {
            let barrier = [vk::ImageMemoryBarrier2::default()
                .src_stage_mask(vk::PipelineStageFlags2::ALL_TRANSFER)
                .src_access_mask(source_access)
                .dst_stage_mask(target_stage)
                .dst_access_mask(target_access)
                .old_layout(old)
                .new_layout(new)
                .image(target)
                .subresource_range(color_range(0, 1))];
            let info = vk::DependencyInfo::default().image_memory_barriers(&barrier);
            unsafe { device.cmd_pipeline_barrier2(self.raw, &info) };
        };
        let corner = |width: u32, height: u32| vk::Offset3D {
            x: width as i32,
            y: height as i32,
            z: 1,
        };
        let region = [vk::ImageBlit::default()
            .src_subresource(color_layer(0))
            .src_offsets([
                vk::Offset3D::default(),
                corner(image.desc.width, image.desc.height),
            ])
            .dst_subresource(color_layer(0))
            .dst_offsets([vk::Offset3D::default(), corner(extent.width, extent.height)])];
        let ready = vk::ImageLayout::TRANSFER_DST_OPTIMAL;
        let write = vk::AccessFlags2::TRANSFER_WRITE;
        let none = vk::AccessFlags2::NONE;
        transition(
            vk::ImageLayout::UNDEFINED,
            ready,
            none,
            vk::PipelineStageFlags2::ALL_TRANSFER,
            write,
        );
        unsafe {
            let general = vk::ImageLayout::GENERAL;
            device.cmd_blit_image(
                self.raw,
                image.raw,
                general,
                target,
                ready,
                &region,
                vk::Filter::LINEAR,
            );
        }
        transition(
            ready,
            vk::ImageLayout::PRESENT_SRC_KHR,
            write,
            vk::PipelineStageFlags2::NONE,
            none,
        );
    }
}
