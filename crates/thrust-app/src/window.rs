use crate::{App, Game, Next};
use thrust_core::Result;
use thrust_platform::{Flow, Host, Input, Instant, Layout, Rumble, Window, WindowConfig};

pub struct Moment<'a> {
    pub window: &'a Window,
    pub delta: f32,
    pub part: f32,
    pub steps: u64,
}

pub trait Show<G: Game> {
    fn start(&mut self, game: &mut G, window: &Window) -> Result<()>;
    fn listen(&mut self, input: &Input, delta: f32, command: &mut G::Command);
    fn stepped(&mut self, _game: &mut G) -> Result<()> {
        Ok(())
    }

    fn draw(&mut self, game: &G, moment: &Moment<'_>) -> Result<Flow>;

    fn finish(&mut self, _game: &mut G) -> Result<()> {
        Ok(())
    }

    fn halted(&self) -> bool {
        false
    }

    fn menu_open(&self) -> Option<bool> {
        None
    }

    fn buttons(&self) -> &Layout {
        &[]
    }

    fn pause(&mut self, _game: &mut G, _paused: bool) {}

    fn rumble(&self, _slot: usize) -> Rumble {
        Rumble::default()
    }
}

struct Windowed<'a, G: Game, S: Show<G>> {
    app: &'a mut App<G>,
    show: &'a mut S,
    last: Option<Instant>,
    started: bool,
}

impl<G: Game, S: Show<G>> Windowed<'_, G, S> {
    fn finish(&mut self) -> Result<()> {
        if std::mem::take(&mut self.started) {
            return self.show.finish(&mut self.app.game);
        }
        Ok(())
    }

    fn work(&mut self, window: &Window, input: &Input) -> Result<Flow> {
        let now = Instant::now();
        let last = self.last.replace(now).unwrap_or(now);
        let delta = (now - last).as_secs_f32();
        let passed = if self.show.halted() { 0.0 } else { delta };
        let show = &mut *self.show;
        show.listen(input, delta, self.app.command());
        let next = self.app.frame_watched(passed, |game| show.stepped(game))?;
        let moment = Moment {
            window,
            delta,
            part: self.app.steps().part(),
            steps: self.app.steps().done(),
        };
        let flow = self.show.draw(&self.app.game, &moment)?;
        Ok(if next == Next::End { Flow::Exit } else { flow })
    }
}

impl<G: Game, S: Show<G>> Host for Windowed<'_, G, S> {
    fn start(&mut self, window: &Window) -> Result<()> {
        self.show.start(&mut self.app.game, window)?;
        self.started = true;
        Ok(())
    }

    fn frame(&mut self, window: &Window, input: &Input) -> Result<Flow> {
        let outcome = self.work(window, input);
        if !matches!(outcome, Ok(Flow::Continue | Flow::Wait | Flow::WaitAtMost(_))) {
            let finished = self.finish();
            return outcome.and_then(|flow| finished.map(|()| flow));
        }
        outcome
    }

    fn menu_open(&self) -> Option<bool> {
        self.show.menu_open()
    }

    fn buttons(&self) -> &Layout {
        self.show.buttons()
    }

    fn pause(&mut self, paused: bool) {
        self.last = None;
        self.show.pause(&mut self.app.game, paused);
    }

    fn rumble(&self, slot: usize) -> Rumble {
        self.show.rumble(slot)
    }
}

pub fn run<G: Game, S: Show<G>>(config: WindowConfig, app: &mut App<G>, show: &mut S) -> Result<()> {
    let mut windowed = Windowed {
        app,
        show,
        last: None,
        started: false,
    };
    let outcome = thrust_platform::run(config, &mut windowed);
    let finished = windowed.finish();
    outcome.and(finished)
}
