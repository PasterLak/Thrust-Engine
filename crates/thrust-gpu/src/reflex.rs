use crate::context::Context;
use crate::failed;
use crate::latency::{Latency, LowLatency};
use crate::presenter::{create_timeline, wait_timeline};
use ash::{nv, vk};
use thrust_core::Result;

const PATIENCE: u64 = 100_000_000;

pub(crate) struct Reflex {
    loader: nv::low_latency2::Device,
    signal: vk::Semaphore,
    value: u64,
}

impl Reflex {
    pub fn new(context: &Context, loader: nv::low_latency2::Device) -> Result<Self> {
        Ok(Self {
            loader,
            signal: create_timeline(context)?,
            value: 0,
        })
    }

    pub fn configure(&self, chain: vk::SwapchainKHR, latency: &Latency) -> Result<()> {
        let interval = latency.frame_limit.filter(|frames| *frames >= 1.0);
        let info = vk::LatencySleepModeInfoNV::default()
            .low_latency_mode(true)
            .low_latency_boost(latency.mode == LowLatency::Boost)
            .minimum_interval_us(interval.map_or(0, |frames| (1e6 / frames) as u32));
        unsafe { self.loader.set_latency_sleep_mode(chain, Some(&info)) }
            .map_err(failed("set low latency mode"))
    }

    pub fn sleep(&mut self, device: &ash::Device, chain: vk::SwapchainKHR) -> Result<()> {
        self.value += 1;
        let info = vk::LatencySleepInfoNV::default()
            .signal_semaphore(self.signal)
            .value(self.value);
        unsafe { self.loader.latency_sleep(chain, &info) }.map_err(failed("latency sleep"))?;
        match wait_timeline(device, self.signal, self.value, PATIENCE) {
            Ok(()) | Err(vk::Result::TIMEOUT) => Ok(()),
            Err(error) => Err(failed("latency sleep")(error)),
        }
    }

    pub fn mark(&self, chain: vk::SwapchainKHR, id: u64, markers: &[vk::LatencyMarkerNV]) {
        for marker in markers {
            let info = vk::SetLatencyMarkerInfoNV::default()
                .present_id(id)
                .marker(*marker);
            unsafe { self.loader.set_latency_marker(chain, &info) };
        }
    }

    pub fn destroy(self, context: &Context) {
        unsafe { context.device.destroy_semaphore(self.signal, None) };
    }
}
