use crate::Instant;
use crate::composing::belongs_to_method;
use crate::cursor::{CursorId, CursorImage, Cursors};
use crate::entry;
use crate::gamepad::Pads;
#[cfg(windows)]
use crate::icons::with_icons;
use crate::keys::{map_key, physical_key};
use crate::picture;
use crate::typing::strokes;
use crate::{GAMEPADS, Input, Key, Layout, Rumble};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use thrust_core::{Error, Result};
use winit::application::ApplicationHandler;
#[cfg(not(any(target_os = "ios", target_family = "wasm")))]
use winit::dpi::PhysicalSize;
use winit::event::{
    DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, StartCause, WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, ControlFlow, OwnedDisplayHandle};
use winit::keyboard::PhysicalKey;
#[cfg(target_os = "ios")]
use winit::platform::ios::WindowAttributesExtIOS;
use winit::window::{CursorGrabMode, Fullscreen, WindowId};

const LONGEST_FRAME: f32 = 0.05;
const DRAWN_BY_SYSTEM: bool = cfg!(target_os = "ios");
const HIDDEN_PAUSE: Duration = Duration::from_millis(33);

pub struct WindowConfig {
    pub title: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone)]
pub struct Window(Arc<Shared>);

struct Shared {
    window: winit::window::Window,
    cursors: Mutex<Cursors>,
    writing: Mutex<Option<[i32; 4]>>,
    _display: OwnedDisplayHandle,
}

#[derive(PartialEq, Eq)]
pub enum Flow {
    Continue,
    Wait,
    WaitAtMost(Duration),
    Exit,
}

pub trait Host {
    fn start(&mut self, window: &Window) -> Result<()>;
    fn frame(&mut self, window: &Window, input: &Input) -> Result<Flow>;
    fn menu_open(&self) -> Option<bool> {
        None
    }
    fn buttons(&self) -> &Layout {
        &[]
    }
    fn pause(&mut self, _paused: bool) {}
    fn rumble(&self, _slot: usize) -> Rumble {
        Rumble::default()
    }
}

impl Window {
    pub(crate) fn raw(&self) -> &winit::window::Window {
        &self.0.window
    }

    #[cfg(not(target_family = "wasm"))]
    pub fn size(&self) -> [u32; 2] {
        if cfg!(target_os = "ios") {
            self.0.window.outer_size().into()
        } else {
            self.0.window.inner_size().into()
        }
    }

    pub fn safe_area(&self) -> [u32; 4] {
        let window = &self.0.window;
        let [width, height] = self.size();
        let corners = (window.inner_position(), window.outer_position());
        if cfg!(target_os = "ios")
            && let (Ok(inner), Ok(outer)) = corners
        {
            let [left, top] = [inner.x - outer.x, inner.y - outer.y].map(|side| side.max(0) as u32);
            let size = window.inner_size();
            return [left, top, size.width, size.height];
        }
        entry::safe_area([width, height]).unwrap_or([0, 0, width, height])
    }

    pub fn scale(&self) -> f64 {
        self.0.window.scale_factor()
    }

    pub fn set_title(&self, title: &str) {
        self.0.window.set_title(title);
    }

    fn cursors(&self) -> MutexGuard<'_, Cursors> {
        self.0.cursors.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn replace_writing(&self, place: Option<[i32; 4]>) -> Option<[i32; 4]> {
        let mut writing = self.0.writing.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::replace(&mut *writing, place)
    }

    fn is_writing(&self) -> bool {
        let writing = self.0.writing.lock().unwrap_or_else(PoisonError::into_inner);
        writing.is_some()
    }

    pub fn add_cursor(&self, image: CursorImage) -> Result<CursorId> {
        self.cursors().add(image)
    }

    pub fn show_cursor(&self, cursor: Option<CursorId>) {
        self.cursors().show(cursor);
    }

    pub fn shape_cursor(&self, name: &str) {
        self.cursors().shape(name);
    }

    pub fn confine_cursor(&self, confine: bool) {
        if self.cursors().confine(confine) {
            self.keep_cursor();
        }
    }

    fn keep_cursor(&self) {
        let window = &self.0.window;
        let mode = if self.cursors().confined && window.has_focus() {
            CursorGrabMode::Confined
        } else {
            CursorGrabMode::None
        };
        let _ = window.set_cursor_grab(mode);
    }

    fn dress_cursor(&self, target: &ActiveEventLoop) {
        if let Some(cursor) = self.cursors().change(target) {
            self.0.window.set_cursor(cursor);
        }
    }

    pub fn show_picture(&self, pixels: &[u32], size: [u32; 2]) {
        picture::show(&self.0.window, self.size(), pixels, size);
    }

    fn put_away(&self) -> bool {
        let window = &self.0.window;
        cfg!(target_os = "macos")
            && (window.is_minimized() == Some(true) || window.is_visible() == Some(false))
    }

    fn capture_cursor(&self, capture: bool) -> bool {
        let captured = capture
            && (self.0.window.set_cursor_grab(CursorGrabMode::Locked).is_ok()
                || self.0.window.set_cursor_grab(CursorGrabMode::Confined).is_ok());
        if !captured {
            self.keep_cursor();
        }
        self.0.window.set_cursor_visible(!captured);
        captured
    }

    pub fn is_fullscreen(&self) -> bool {
        self.0.window.fullscreen().is_some()
    }

    pub fn set_fullscreen(&self, wanted: bool) {
        if wanted != self.is_fullscreen() {
            let mode = wanted.then_some(Fullscreen::Borderless(None));
            self.0.window.set_fullscreen(mode);
        }
    }
}

struct Runner<'a, H: Host> {
    config: WindowConfig,
    host: &'a mut H,
    window: Option<Window>,
    input: Input,
    pads: Pads,
    focused: bool,
    last: Instant,
    menu_was_open: bool,
    waiting: bool,
    hidden: bool,
    paused: bool,
    again: bool,
    outcome: Result<()>,
}

pub fn run<H: Host>(config: WindowConfig, host: &mut H) -> Result<()> {
    let events = entry::event_loop().map_err(Error::wrap("platform.events", "event loop"))?;
    events.set_control_flow(ControlFlow::Poll);
    let mut runner = Runner {
        config,
        host,
        window: None,
        input: Input::default(),
        pads: Pads::default(),
        focused: true,
        last: Instant::now(),
        menu_was_open: false,
        waiting: false,
        hidden: false,
        paused: false,
        again: false,
        outcome: Ok(()),
    };
    events
        .run_app(&mut runner)
        .map_err(Error::wrap("platform.events", "event loop"))?;
    entry::release_surfaces();
    runner.outcome
}

impl<H: Host> Runner<'_, H> {
    fn finish(&mut self, target: &ActiveEventLoop, outcome: Result<()>) {
        self.outcome = outcome;
        self.exit(target);
    }

    fn exit(&self, target: &ActiveEventLoop) {
        if cfg!(target_os = "ios") {
            if let Err(error) = &self.outcome {
                crate::show_error(&self.config.title, &error.to_string());
            }
            std::process::exit(i32::from(self.outcome.is_err()));
        }
        #[cfg(target_family = "wasm")]
        crate::web::show_outcome(&self.config.title, &self.outcome);
        target.exit();
    }

    fn create(&mut self, target: &ActiveEventLoop) -> Result<()> {
        let attributes = winit::window::Window::default_attributes().with_title(&self.config.title);
        #[cfg(target_family = "wasm")]
        let attributes = crate::web::attributes(attributes);
        #[cfg(not(any(target_os = "ios", target_family = "wasm")))]
        let attributes = attributes.with_inner_size(PhysicalSize::new(self.config.width, self.config.height));
        #[cfg(target_os = "linux")]
        let attributes = crate::entry_name::named(attributes);
        #[cfg(windows)]
        let attributes = with_icons(attributes).with_visible(false);
        #[cfg(target_os = "ios")]
        let attributes = attributes
            .with_prefers_status_bar_hidden(true)
            .with_prefers_home_indicator_hidden(true);
        let window = target
            .create_window(attributes)
            .map_err(Error::wrap("platform.window", "create window"))?;
        let window = Window(Arc::new(Shared {
            window,
            cursors: Mutex::default(),
            writing: Mutex::default(),
            _display: target.owned_display_handle(),
        }));
        #[cfg(windows)]
        {
            picture::blacken(&window);
            window.0.window.set_visible(true);
        }
        #[cfg(target_os = "macos")]
        crate::quit::attach();
        self.host.start(&window)?;
        window.0.window.request_redraw();
        self.window = Some(window);
        Ok(())
    }

    fn wake(&self) {
        if let Some(window) = self.window.as_ref().filter(|_| self.waiting) {
            window.0.window.request_redraw();
        }
    }

    fn read_gamepads(&mut self) {
        for (slot, state) in self.pads.poll().into_iter().enumerate() {
            if self.focused {
                self.input.set_gamepad(slot, state);
            } else {
                self.input.mute_gamepad(slot, state);
            }
        }
    }

    fn shake_gamepads(&mut self) {
        for slot in 0..GAMEPADS {
            let wanted = if self.focused {
                self.host.rumble(slot)
            } else {
                Rumble::default()
            };
            self.pads.rumble(slot, wanted);
        }
    }

    fn redraw(&mut self, target: &ActiveEventLoop) {
        if self.paused {
            return;
        }
        self.read_gamepads();
        let delta = self.last.elapsed().as_secs_f32().min(LONGEST_FRAME);
        self.last = Instant::now();
        self.input.play(self.host.buttons(), delta);
        let Some(window) = &self.window else { return };
        #[cfg(target_family = "wasm")]
        crate::web::follow_cursor(window, &mut self.input);
        if self.input.pressed(Key::Fullscreen) {
            window.set_fullscreen(!window.is_fullscreen());
        }
        let menu = self.host.menu_open();
        if let Some(open) = menu {
            if open && self.input.captured {
                self.input.captured = window.capture_cursor(false);
            } else if !open && self.menu_was_open {
                self.input.captured = window.capture_cursor(true);
            }
            self.menu_was_open = open;
        } else if self.input.pressed(Key::Escape) {
            if !self.input.captured && !cfg!(target_family = "wasm") {
                self.exit(target);
                return;
            }
            self.input.captured = window.capture_cursor(false);
        }
        let result = self.host.frame(window, &self.input);
        self.input.end_frame();
        if !window.is_writing() {
            self.input.compose("");
        }
        window.dress_cursor(target);
        let sleep = match result {
            Ok(Flow::Wait) => Some(ControlFlow::Wait),
            Ok(Flow::WaitAtMost(time)) => Some(ControlFlow::wait_duration(time)),
            Ok(Flow::Continue) if self.hidden || window.put_away() => {
                Some(ControlFlow::wait_duration(HIDDEN_PAUSE))
            }
            _ => None,
        };
        self.waiting = sleep.is_some();
        let steady = if DRAWN_BY_SYSTEM {
            ControlFlow::wait_duration(Duration::ZERO)
        } else {
            ControlFlow::Poll
        };
        target.set_control_flow(sleep.unwrap_or(steady));
        if DRAWN_BY_SYSTEM {
            self.again = !self.waiting;
        } else if !self.waiting {
            window.0.window.request_redraw();
        }
        match result {
            Ok(Flow::Continue | Flow::Wait | Flow::WaitAtMost(_)) => self.shake_gamepads(),
            Ok(Flow::Exit) => self.exit(target),
            Err(error) => self.finish(target, Err(error)),
        }
    }
}

impl<H: Host> ApplicationHandler for Runner<'_, H> {
    fn new_events(&mut self, target: &ActiveEventLoop, cause: StartCause) {
        if matches!(cause, StartCause::ResumeTimeReached { .. }) {
            if DRAWN_BY_SYSTEM {
                target.set_control_flow(ControlFlow::Wait);
            }
            self.wake();
        }
    }

    fn resumed(&mut self, target: &ActiveEventLoop) {
        let outcome = match &self.window {
            Some(window) => entry::restore_surfaces(window),
            None => self.create(target),
        };
        if let Err(error) = outcome {
            self.finish(target, Err(error));
            return;
        }
        if std::mem::take(&mut self.paused) {
            self.host.pause(false);
            if let Some(window) = &self.window {
                window.0.window.request_redraw();
            }
        }
    }

    fn about_to_wait(&mut self, _: &ActiveEventLoop) {
        if std::mem::take(&mut self.again)
            && let Some(window) = &self.window
        {
            window.0.window.request_redraw();
        }
    }

    fn suspended(&mut self, target: &ActiveEventLoop) {
        self.paused = true;
        self.input.release_all();
        self.host.pause(true);
        entry::release_surfaces();
        target.set_control_flow(ControlFlow::Wait);
    }

    fn window_event(&mut self, target: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if !matches!(event, WindowEvent::RedrawRequested) {
            self.wake();
        }
        match event {
            WindowEvent::CloseRequested => self.exit(target),
            WindowEvent::RedrawRequested => self.redraw(target),
            WindowEvent::Occluded(hidden) => self.hidden = hidden,
            WindowEvent::Focused(false) => {
                self.focused = false;
                self.shake_gamepads();
                self.input.release_all();
                if let Some(window) = &self.window {
                    self.input.captured = window.capture_cursor(false);
                }
            }
            WindowEvent::Focused(true) => {
                self.focused = true;
                if let Some(window) = &self.window {
                    window.keep_cursor();
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                self.input.set(Key::Click, true);
                if let Some(window) = &self.window
                    && !self.menu_was_open
                {
                    self.input.captured = window.capture_cursor(true);
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => self.input.set(Key::Click, false),
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Right,
                ..
            } => self.input.set(Key::SecondClick, state == ElementState::Pressed),
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Middle,
                ..
            } => self.input.set(Key::MiddleClick, state == ElementState::Pressed),
            WindowEvent::MouseWheel { delta, .. } => {
                self.input.scroll += match delta {
                    MouseScrollDelta::LineDelta(_, lines) => lines,
                    MouseScrollDelta::PixelDelta(offset) => offset.y as f32 / 40.0,
                };
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(window) = &self.window {
                    let size = window.size();
                    self.input.cursor = [
                        position.x as f32 / size[0].max(1) as f32,
                        position.y as f32 / size[1].max(1) as f32,
                    ];
                }
            }
            WindowEvent::Touch(touch) => {
                if let Some(window) = &self.window {
                    let size = window.size();
                    let place = [
                        touch.location.x as f32 / size[0].max(1) as f32,
                        touch.location.y as f32 / size[1].max(1) as f32,
                    ];
                    self.input.touch(touch.id, touch.phase, place);
                }
            }
            WindowEvent::Ime(event) => self.input.ime(&event),
            WindowEvent::ModifiersChanged(modifiers) => self.input.modifiers = (&modifiers).into(),
            WindowEvent::KeyboardInput { event, .. } => {
                let down = event.state == ElementState::Pressed;
                if down && (belongs_to_method(&event) || !self.input.composing().is_empty()) {
                    return;
                }
                let modifiers = self.input.modifiers;
                let input = &mut self.input;
                strokes(&event, modifiers, |stroke| input.stroke(stroke));
                if let PhysicalKey::Code(code) = physical_key(&event)
                    && let Some(key) = map_key(code)
                {
                    self.input.set(key, down);
                    if down {
                        self.input.strike(key);
                    }
                }
                if let Some(text) = event.text.filter(|_| down) {
                    self.input.write(&text);
                }
            }
            _ => {}
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta } = event
            && self.input.captured
        {
            self.input.look[0] += delta.0 as f32;
            self.input.look[1] += delta.1 as f32;
        }
    }
}
