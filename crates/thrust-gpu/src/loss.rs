use crate::device::{Gpu, MAX_PASSES};
use crate::failed;
use crate::foundation::FrameSlot;
use ash::vk;
use thrust_core::Error;

impl Gpu {
    pub(crate) fn lost(&self, context: &'static str) -> impl FnOnce(vk::Result) -> Error {
        self.stopped(context, 0)
    }

    pub(crate) fn refused(&self, context: &'static str) -> impl FnOnce(vk::Result) -> Error {
        self.stopped(context, 1)
    }

    fn stopped(&self, context: &'static str, from: usize) -> impl FnOnce(vk::Result) -> Error {
        move |result| {
            if result != vk::Result::ERROR_DEVICE_LOST {
                return failed(context)(result);
            }
            let count = self.frames.len();
            let told = (from..count)
                .map(|later| &self.frames[(self.frame + later) % count])
                .find_map(|slot| reached(&slot.passes.borrow(), &self.marks(slot)));
            let told = told.unwrap_or_else(|| "every known pass was finished".to_owned());
            Error::new("gpu.device_lost", format!("{context}: {result:?}, {told}"))
        }
    }

    fn marks(&self, slot: &FrameSlot) -> [[bool; 2]; MAX_PASSES as usize] {
        let mut read = [[0u64; 2]; MAX_PASSES as usize * 2];
        let count = slot.passes.borrow().len() * 2;
        if count > 0 {
            let flags = vk::QueryResultFlags::TYPE_64 | vk::QueryResultFlags::WITH_AVAILABILITY;
            let device = &self.context.device;
            let _ = unsafe { device.get_query_pool_results(slot.queries, 0, &mut read[..count], flags) };
        }
        std::array::from_fn(|pass| [0, 1].map(|end| read[pass * 2 + end][1] != 0))
    }
}

fn reached(passes: &[&'static str], marks: &[[bool; 2]]) -> Option<String> {
    let open = marks[..passes.len()].iter().position(|[_, ended]| !ended)?;
    let before = match open.checked_sub(1) {
        Some(last) => format!("the last finished pass is `{}`", passes[last]),
        None => "no pass of the frame is known to be finished".to_owned(),
    };
    let how = if marks[open][0] { "had begun" } else { "came next" };
    Some(format!("{before}, `{}` {how}", passes[open]))
}

#[cfg(test)]
mod tests {
    use super::reached;
    use crate::device::{Gpu, GpuConfig};
    use ash::vk;
    use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle};

    #[derive(Clone)]
    struct NoWindow;

    impl HasWindowHandle for NoWindow {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            Err(HandleError::Unavailable)
        }
    }

    impl HasDisplayHandle for NoWindow {
        fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
            Err(HandleError::Unavailable)
        }
    }

    #[test]
    fn the_pass_that_stopped_is_named() {
        let passes = ["shadows", "light", "fog"];
        let told = |marks: [[bool; 2]; 3]| reached(&passes, &marks);
        let (done, begun, waiting) = ([true; 2], [true, false], [false; 2]);
        assert_eq!(told([done; 3]), None);
        assert_eq!(
            told([done, begun, waiting]).as_deref(),
            Some("the last finished pass is `shadows`, `light` had begun")
        );
        assert_eq!(
            told([done, done, waiting]).as_deref(),
            Some("the last finished pass is `light`, `fog` came next")
        );
        assert_eq!(
            told([waiting; 3]).as_deref(),
            Some("no pass of the frame is known to be finished, `shadows` came next")
        );
    }

    #[test]
    #[ignore = "needs a graphics card"]
    fn the_marks_of_real_frames_are_read() {
        let config = GpuConfig { validation: false };
        let mut gpu = Gpu::new(config, None::<&NoWindow>).unwrap();
        let told = |gpu: &Gpu| gpu.lost("test")(vk::Result::ERROR_DEVICE_LOST).to_string();
        let commands = gpu.begin_frame().unwrap();
        commands.timed("first", |_, _| {});
        commands.submit().unwrap();
        gpu.wait_idle().unwrap();
        assert!(told(&gpu).contains("every known pass was finished"));
        let commands = gpu.begin_frame().unwrap();
        commands.timed("second", |_, _| {});
        assert!(told(commands.gpu).contains("`second` came next"));
        commands.submit().unwrap();
        gpu.wait_idle().unwrap();
        assert!(told(&gpu).contains("every known pass was finished"));
    }
}
