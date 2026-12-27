use crate::RATE;
use crate::game::{Match, Orders};
use crate::show::Pitch;
use thrust_app::{Command, Game, Moment, Next, Show, Step, Steps};
use thrust_core::Result;
use thrust_platform::{Flow, Host, Input, Instant, Layout, Window, WindowConfig};

struct OwnLoop<'a> {
    game: Match,
    pitch: &'a mut Pitch,
    orders: Orders,
    steps: Steps,
    last: Instant,
}

impl Host for OwnLoop<'_> {
    fn start(&mut self, window: &Window) -> Result<()> {
        self.pitch.start(&mut self.game, window)
    }

    fn frame(&mut self, window: &Window, input: &Input) -> Result<Flow> {
        let delta = self.last.elapsed().as_secs_f32();
        self.last = Instant::now();
        self.pitch.listen(input, delta, &mut self.orders);
        let passed = if self.pitch.halted() { 0.0 } else { delta };
        for number in self.steps.advance(passed) {
            let step = Step {
                number,
                seconds: self.steps.seconds(),
            };
            if self.game.step(step, &self.orders)? == Next::End {
                return Ok(Flow::Exit);
            }
            self.orders.settle();
        }
        let moment = Moment {
            window,
            delta,
            part: self.steps.part(),
            steps: self.steps.done(),
        };
        self.pitch.draw(&self.game, &moment)
    }

    fn menu_open(&self) -> Option<bool> {
        self.pitch.menu_open()
    }

    fn buttons(&self) -> &Layout {
        self.pitch.buttons()
    }
}

pub fn run(config: WindowConfig, pitch: &mut Pitch) -> Result<()> {
    let mut own = OwnLoop {
        game: Match::new()?,
        pitch,
        orders: Orders::default(),
        steps: Steps::new(RATE)?,
        last: Instant::now(),
    };
    thrust_platform::run(config, &mut own)?;
    own.pitch.finish(&mut own.game)
}
