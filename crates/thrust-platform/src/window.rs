use crate::cursor::{CursorId, CursorImage, Cursors};
use crate::keys::map_key;
use crate::{Input, Key};
use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use thrust_core::{Error, Result};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, OwnedDisplayHandle};
use winit::keyboard::PhysicalKey;
#[cfg(windows)]
use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
use winit::window::{CursorGrabMode, Fullscreen, WindowId};
#[cfg(windows)]
use winit::window::{Icon, WindowAttributes};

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
    _display: OwnedDisplayHandle,
}

#[derive(PartialEq, Eq)]
pub enum Flow {
    Continue,
    Exit,
}

pub trait Host {
    fn start(&mut self, window: &Window) -> Result<()>;
    fn frame(&mut self, window: &Window, input: &Input) -> Result<Flow>;
    fn menu_open(&self) -> Option<bool> {
        None
    }
}

impl Window {
    pub fn size(&self) -> [u32; 2] {
        self.0.window.inner_size().into()
    }

    pub fn set_title(&self, title: &str) {
        self.0.window.set_title(title);
    }

    fn cursors(&self) -> MutexGuard<'_, Cursors> {
        self.0.cursors.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn add_cursor(&self, image: CursorImage) -> Result<CursorId> {
        self.cursors().add(image)
    }

    pub fn show_cursor(&self, cursor: Option<CursorId>) {
        self.cursors().show(cursor);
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

impl HasWindowHandle for Window {
    fn window_handle(&self) -> std::result::Result<WindowHandle<'_>, HandleError> {
        self.0.window.window_handle()
    }
}

impl HasDisplayHandle for Window {
    fn display_handle(&self) -> std::result::Result<DisplayHandle<'_>, HandleError> {
        self.0.window.display_handle()
    }
}

struct Runner<'a, H: Host> {
    config: WindowConfig,
    host: &'a mut H,
    window: Option<Window>,
    input: Input,
    menu_was_open: bool,
    outcome: Result<()>,
}

pub fn run<H: Host>(config: WindowConfig, host: &mut H) -> Result<()> {
    let events = EventLoop::new().map_err(Error::wrap("platform.events", "event loop"))?;
    events.set_control_flow(ControlFlow::Poll);
    let mut runner = Runner {
        config,
        host,
        window: None,
        input: Input::default(),
        menu_was_open: false,
        outcome: Ok(()),
    };
    events
        .run_app(&mut runner)
        .map_err(Error::wrap("platform.events", "event loop"))?;
    runner.outcome
}

impl<H: Host> Runner<'_, H> {
    fn finish(&mut self, target: &ActiveEventLoop, outcome: Result<()>) {
        self.outcome = outcome;
        target.exit();
    }

    fn create(&mut self, target: &ActiveEventLoop) -> Result<()> {
        let attributes = winit::window::Window::default_attributes()
            .with_title(&self.config.title)
            .with_inner_size(PhysicalSize::new(self.config.width, self.config.height));
        #[cfg(windows)]
        let attributes = with_icons(attributes);
        let window = target
            .create_window(attributes)
            .map_err(Error::wrap("platform.window", "create window"))?;
        let window = Window(Arc::new(Shared {
            window,
            cursors: Mutex::default(),
            _display: target.owned_display_handle(),
        }));
        self.host.start(&window)?;
        window.0.window.request_redraw();
        self.window = Some(window);
        Ok(())
    }

    fn redraw(&mut self, target: &ActiveEventLoop) {
        let Some(window) = &self.window else { return };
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
            if !self.input.captured {
                target.exit();
                return;
            }
            self.input.captured = window.capture_cursor(false);
        }
        let result = self.host.frame(window, &self.input);
        self.input.end_frame();
        window.dress_cursor(target);
        window.0.window.request_redraw();
        match result {
            Ok(Flow::Continue) => {}
            Ok(Flow::Exit) => target.exit(),
            Err(error) => self.finish(target, Err(error)),
        }
    }
}

impl<H: Host> ApplicationHandler for Runner<'_, H> {
    fn resumed(&mut self, target: &ActiveEventLoop) {
        if self.window.is_none()
            && let Err(error) = self.create(target)
        {
            self.finish(target, Err(error));
        }
    }

    fn window_event(&mut self, target: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => target.exit(),
            WindowEvent::RedrawRequested => self.redraw(target),
            WindowEvent::Focused(false) => {
                self.input.release_all();
                if let Some(window) = &self.window {
                    self.input.captured = window.capture_cursor(false);
                }
            }
            WindowEvent::Focused(true) => {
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
            WindowEvent::KeyboardInput { event, .. } => {
                let down = event.state == ElementState::Pressed;
                if let PhysicalKey::Code(code) = event.physical_key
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

#[cfg(windows)]
fn with_icons(attributes: WindowAttributes) -> WindowAttributes {
    const PROJECT_ICON: u16 = 1;
    const ENGINE_ICON: u16 = 32000;
    let icon = |side: u32| {
        let size = Some(PhysicalSize::new(side, side));
        [PROJECT_ICON, ENGINE_ICON]
            .into_iter()
            .find_map(|id| Icon::from_resource(id, size).ok())
    };
    attributes.with_window_icon(icon(32)).with_taskbar_icon(icon(64))
}
