use crate::Steps;
#[cfg(not(target_family = "wasm"))]
use crate::Stop;
use thrust_core::Result;

#[cfg(not(target_family = "wasm"))]
const LONGEST_SLEEP: f64 = 0.1;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Next {
    Go,
    End,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Step {
    pub number: u64,
    pub seconds: f32,
}

pub trait Command: Default {
    fn settle(&mut self);
}

impl Command for () {
    fn settle(&mut self) {}
}

pub trait Game {
    type Command: Command;

    fn step(&mut self, step: Step, command: &Self::Command) -> Result<Next>;
}

pub struct App<G: Game> {
    pub game: G,
    steps: Steps,
    command: G::Command,
    ended: bool,
}

impl<G: Game> App<G> {
    pub fn new(game: G, steps: Steps) -> Self {
        Self {
            game,
            steps,
            command: G::Command::default(),
            ended: false,
        }
    }

    pub fn steps(&self) -> &Steps {
        &self.steps
    }

    pub fn has_ended(&self) -> bool {
        self.ended
    }

    fn step(&mut self, number: u64) -> Result<()> {
        let step = Step {
            number,
            seconds: self.steps.seconds(),
        };
        self.ended = self.game.step(step, &self.command)? == Next::End;
        self.command.settle();
        Ok(())
    }

    fn pass(&mut self, delta: f32, mut goes_on: impl FnMut(u64, &mut G::Command) -> bool) -> Result<()> {
        for number in self.steps.advance(delta) {
            if self.ended || !goes_on(number, &mut self.command) {
                self.steps.cut(number);
                break;
            }
            self.step(number)?;
        }
        Ok(())
    }

    fn next(&self) -> Next {
        if self.ended { Next::End } else { Next::Go }
    }

    pub fn frame(&mut self, delta: f32, listen: impl FnOnce(&mut G::Command)) -> Result<Next> {
        listen(&mut self.command);
        self.pass(delta, |_, _| true)?;
        Ok(self.next())
    }

    pub fn command(&mut self) -> &mut G::Command {
        &mut self.command
    }

    pub fn frame_watched(
        &mut self,
        delta: f32,
        mut stepped: impl FnMut(&mut G) -> Result<()>,
    ) -> Result<Next> {
        for number in self.steps.advance(delta) {
            if self.ended {
                self.steps.cut(number);
                break;
            }
            self.step(number)?;
            stepped(&mut self.game)?;
        }
        Ok(self.next())
    }

    pub fn play(&mut self, count: u64, mut commands: impl FnMut(u64, &mut G::Command)) -> Result<Next> {
        for number in self.steps.skip(count) {
            if self.ended {
                self.steps.cut(number);
                break;
            }
            commands(number, &mut self.command);
            self.step(number)?;
        }
        Ok(self.next())
    }

    #[cfg(not(target_family = "wasm"))]
    pub fn serve(&mut self, stop: &Stop, mut commands: impl FnMut(u64, &mut G::Command)) -> Result<()> {
        use std::time::{Duration, Instant};
        let mut last = Instant::now();
        while !self.ended && !stop.is_asked() {
            let now = Instant::now();
            self.pass((now - last).as_secs_f32(), |number, command| {
                commands(number, command);
                !stop.is_asked()
            })?;
            last = now;
            let rest = self.steps.until_next().min(LONGEST_SLEEP) - now.elapsed().as_secs_f64();
            std::thread::sleep(Duration::from_secs_f64(rest.max(0.0)));
        }
        Ok(())
    }
}
