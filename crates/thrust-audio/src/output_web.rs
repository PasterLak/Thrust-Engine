use crate::{Frame, Source};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use thrust_core::{Error, Result};
use wasm_bindgen::prelude::Closure;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{AudioContext, AudioContextState, Window};

const BLOCK: usize = 1024;
const PULSE: i32 = 15;
const SHORTEST_LEAD: f64 = 0.06;
const LONGEST_LEAD: f64 = 0.2;
const GESTURES: [&str; 4] = ["pointerdown", "pointerup", "touchend", "keydown"];

struct Player {
    context: AudioContext,
    source: RefCell<Box<dyn Source>>,
    frames: RefCell<[Frame; BLOCK]>,
    side: RefCell<[f32; BLOCK]>,
    next: Cell<f64>,
    lead: Cell<f64>,
    wanted: Cell<bool>,
}

pub struct Output {
    player: Rc<Player>,
    window: Window,
    timer: i32,
    pulse: Closure<dyn FnMut()>,
    wake: Closure<dyn FnMut()>,
}

fn failed(value: JsValue) -> Error {
    Error::new("audio.stream", format!("{value:?}"))
}

impl Player {
    fn wake(&self) -> Result<()> {
        if self.wanted.get() && self.context.state() == AudioContextState::Suspended {
            let _started = self.context.resume().map_err(failed)?;
        }
        Ok(())
    }

    fn pulse(&self, hidden: bool) -> Result<()> {
        if hidden {
            if self.context.state() == AudioContextState::Running {
                let _stopped = self.context.suspend().map_err(failed)?;
            }
            return Ok(());
        }
        if self.next.get() > 0.0 {
            self.wake()?;
        }
        if self.context.state() != AudioContextState::Running {
            return Ok(());
        }
        let now = self.context.current_time();
        if self.next.get() < now {
            if self.next.get() > 0.0 {
                self.lead.set((self.lead.get() * 1.3).min(LONGEST_LEAD));
            }
            self.next.set(now + 0.01);
        }
        while self.next.get() < now + self.lead.get() {
            self.play_block()?;
        }
        Ok(())
    }

    fn play_block(&self) -> Result<()> {
        let rate = self.context.sample_rate();
        let mut frames = self.frames.borrow_mut();
        self.source.borrow_mut().fill(&mut frames[..], rate);
        let buffer = self
            .context
            .create_buffer(2, BLOCK as u32, rate)
            .map_err(failed)?;
        let mut side = self.side.borrow_mut();
        for channel in 0..2 {
            for (sample, frame) in side.iter_mut().zip(frames.iter()) {
                *sample = frame[channel];
            }
            buffer
                .copy_to_channel(&side[..], channel as i32)
                .map_err(failed)?;
        }
        let node = self.context.create_buffer_source().map_err(failed)?;
        node.set_buffer(Some(&buffer));
        node.connect_with_audio_node(&self.context.destination())
            .map_err(failed)?;
        node.start_with_when(self.next.get()).map_err(failed)?;
        self.next.set(self.next.get() + BLOCK as f64 / f64::from(rate));
        Ok(())
    }
}

fn report(outcome: Result<()>) {
    if let Err(error) = outcome {
        web_sys::console::error_1(&error.to_string().into());
    }
}

impl Output {
    pub fn start(source: impl Source) -> Result<Self> {
        let window = web_sys::window().ok_or_else(|| Error::new("audio.device", "no window"))?;
        let player = Rc::new(Player {
            context: AudioContext::new().map_err(failed)?,
            source: RefCell::new(Box::new(source)),
            frames: RefCell::new([Frame::default(); BLOCK]),
            side: RefCell::new([0.0; BLOCK]),
            next: Cell::new(0.0),
            lead: Cell::new(SHORTEST_LEAD),
            wanted: Cell::new(true),
        });
        let (own, other) = (player.clone(), player.clone());
        let page = window.document();
        let pulse = Closure::<dyn FnMut()>::new(move || {
            report(own.pulse(page.as_ref().is_some_and(web_sys::Document::hidden)));
        });
        let wake = Closure::<dyn FnMut()>::new(move || report(other.wake()));
        let call = pulse.as_ref().unchecked_ref();
        let timer = window
            .set_interval_with_callback_and_timeout_and_arguments_0(call, PULSE)
            .map_err(failed)?;
        let output = Self {
            player,
            window,
            timer,
            pulse,
            wake,
        };
        for gesture in GESTURES {
            output
                .window
                .add_event_listener_with_callback_and_bool(gesture, output.on_gesture(), true)
                .map_err(failed)?;
        }
        Ok(output)
    }

    fn on_gesture(&self) -> &js_sys::Function {
        self.wake.as_ref().unchecked_ref()
    }

    pub fn is_lost(&self) -> bool {
        self.player.context.state() == AudioContextState::Closed
    }

    pub fn set_playing(&self, playing: bool) -> Result<()> {
        self.player.wanted.set(playing);
        if playing {
            return self.player.wake();
        }
        let _stopped = self.player.context.suspend().map_err(failed)?;
        Ok(())
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        self.window.clear_interval_with_handle(self.timer);
        for gesture in GESTURES {
            let _ =
                self.window
                    .remove_event_listener_with_callback_and_bool(gesture, self.on_gesture(), true);
        }
        let _closing = self.player.context.close();
        let _ = &self.pulse;
    }
}
