use crate::endpoint::Endpoint;
use crate::link::{Link, Message};
use crate::project::{Project, Setup};
use crate::session::Session;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};
use thrust_core::Result;
use thrust_reflect::Registry;

const IDLE_WAIT: Duration = Duration::from_millis(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    Continue,
    Exit,
}

pub struct Agent<P: Project> {
    session: Session<P>,
    link: Link,
}

impl<P: Project> Agent<P> {
    pub fn start(setup: Setup) -> Result<Self> {
        let endpoint = Endpoint::place(&setup.name);
        Self::start_at(setup, &endpoint)
    }

    pub fn start_at(setup: Setup, endpoint: &Path) -> Result<Self> {
        Ok(Self {
            link: Link::open(&setup.name, endpoint.into())?,
            session: Session::new(setup),
        })
    }

    pub fn endpoint(&self) -> &Path {
        &self.link.endpoint
    }

    pub fn replace_registry(&mut self, registry: Registry) {
        self.session.replace_registry(registry);
    }

    pub fn step(&self) -> u64 {
        self.session.step
    }

    fn receive(&mut self, project: &mut P, message: Message) {
        match message {
            Message::Closed => self.session.release(),
            Message::Request(request) => {
                let answer = self.session.answer(project, &request);
                self.link.answer(&answer);
            }
        }
    }

    pub fn frame(&mut self, project: &mut P, input: &P::Input, elapsed: Duration) -> Flow {
        while !self.session.quit
            && let Some(message) = self.link.poll()
        {
            self.receive(project, message);
        }
        if self.session.quit {
            return Flow::Exit;
        }
        self.session.live(project, input, elapsed.as_secs_f32());
        Flow::Continue
    }

    pub fn serve(&mut self, project: &mut P) {
        let idle = P::Input::default();
        let mut last = Instant::now();
        loop {
            if !self.session.running {
                let Some(message) = self.link.wait() else {
                    return;
                };
                self.receive(project, message);
                last = Instant::now();
            }
            let elapsed = last.elapsed();
            last = Instant::now();
            if self.frame(project, &idle, elapsed) == Flow::Exit {
                return;
            }
            if self.session.running {
                thread::sleep(IDLE_WAIT);
            }
        }
    }
}
