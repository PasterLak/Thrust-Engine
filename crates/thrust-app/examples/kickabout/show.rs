use crate::game::{BALL, FIELD, GOAL, Match, Orders, PLAYER};
use crate::tries;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use thrust_app::{Moment, Show};
use thrust_asset::save_png;
use thrust_audio::{Decay, Frame, Output, Sine, Source};
use thrust_core::math::{Vec2, vec2};
use thrust_core::{Error, Result};
use thrust_gl::Painter;
use thrust_platform::{
    Action, Actions, Button, Flow, GlConfig, GlContext, GlFlavor, Input, Key, Layout, MENU_BUTTONS, Save,
    Saves, Window,
};
use thrust_ui::{Look, Memory, Pen, Place, Tile, UiInput};

const WALK: [usize; 4] = [0, 1, 2, 3];
const SHORT: u64 = 180;
const ACTIONS: [Action; 4] = [
    Action::new("left").key(Key::Left).button(Button::TiltLeft),
    Action::new("right").key(Key::Right).button(Button::TiltRight),
    Action::new("down").key(Key::Back).button(Button::TiltDown),
    Action::new("up").key(Key::Forward).button(Button::TiltUp),
];

#[derive(Clone, Default)]
struct Bell(Arc<AtomicU32>);

struct Cheer {
    bell: Bell,
    heard: u32,
    tone: Sine,
    level: Decay,
}

impl Source for Cheer {
    fn fill(&mut self, frames: &mut [Frame], rate: f32) {
        let rung = self.bell.0.load(Ordering::Relaxed);
        if rung > self.heard {
            self.level.strike(0.3);
        }
        self.heard = rung;
        for frame in frames {
            let pitch = 440.0 + 110.0 * self.heard as f32;
            *frame = [self.tone.sample(pitch, rate) * self.level.sample(0.5, rate); 2];
        }
    }
}

pub struct Pitch {
    painter: Option<Painter>,
    actions: Actions,
    memory: Memory,
    pointer: UiInput,
    size: [f32; 2],
    bell: Bell,
    sound: Option<Output>,
    saves: Option<Saves>,
    best: Option<f32>,
    open: bool,
    restart: bool,
    leave: bool,
    bot: Option<Vec2>,
}

impl Pitch {
    pub fn new(plays_itself: bool) -> Self {
        Self {
            painter: None,
            actions: Actions::new(&ACTIONS),
            memory: Memory::default(),
            pointer: UiInput::default(),
            size: [1280.0, 720.0],
            bell: Bell::default(),
            sound: None,
            saves: None,
            best: None,
            open: false,
            restart: false,
            leave: false,
            bot: plays_itself.then_some(Vec2::ZERO),
        }
    }

    fn keep(&mut self, seconds: f32) -> Result<()> {
        if self.bot.is_some() || self.best.is_some_and(|best| best <= seconds) {
            return Ok(());
        }
        self.best = Some(seconds);
        let save = Save {
            version: 1,
            info: Vec::new(),
            body: seconds.to_le_bytes().to_vec(),
        };
        self.saves
            .as_mut()
            .map_or(Ok(()), |saves| saves.write_later("best", save))
    }

    fn menu(&mut self, painter: &mut Painter, size: [f32; 2], won: Option<f32>) {
        let (open, best) = (&mut self.open, self.best);
        let (restart, leave) = (&mut self.restart, &mut self.leave);
        let look = Look::for_size(size);
        self.memory.frame(painter, &look, &self.pointer, size, |ui| {
            ui.panel("menu", Place::Middle, 420.0, |ui| {
                ui.title("Kickabout");
                if let Some(seconds) = won {
                    ui.label(&format!("Done in {seconds:.1} s"));
                }
                if let Some(best) = best {
                    ui.label(&format!("Best time {best:.1} s"));
                }
                if won.is_none() && ui.button("Go on") {
                    *open = false;
                }
                if ui.button("New match") {
                    (*restart, *open) = (true, false);
                }
                if ui.button("Leave") {
                    *leave = true;
                }
            });
        });
    }
}

fn disc(painter: &mut Painter, view: &View, place: Vec2, radius: f32, color: [u8; 4]) {
    let radius = radius * view.scale;
    let center = view.middle + place * view.scale;
    painter.tile(&Tile {
        place: [center.x - radius, center.y - radius, radius * 2.0, radius * 2.0],
        radius,
        border: 2.0,
        color,
        edge: [20, 30, 20, 255],
    });
}

struct View {
    middle: Vec2,
    scale: f32,
}

impl View {
    fn rect(&self, from: Vec2, to: Vec2) -> [f32; 4] {
        let (from, size) = (self.middle + from * self.scale, (to - from) * self.scale);
        [from.x, from.y, size.x, size.y]
    }
}

impl Show<Match> for Pitch {
    fn start(&mut self, _: &mut Match, window: &Window) -> Result<()> {
        let config = GlConfig {
            flavor: GlFlavor::Desktop,
            debug: false,
            vertical_sync: true,
        };
        let font = thrust_platform::system_font();
        let font = font.ok_or_else(|| Error::new("kickabout.font", "no system font"))?;
        self.painter = Some(Painter::new(GlContext::for_window(window, config)?, font, 4096)?);
        if self.bot.is_some() {
            return Ok(());
        }
        let cheer = Cheer {
            bell: self.bell.clone(),
            heard: 0,
            tone: Sine::default(),
            level: Decay::default(),
        };
        self.sound = Output::start(cheer).ok();
        self.saves = Saves::open("Thrust Kickabout").ok();
        let kept = self.saves.as_ref().and_then(|saves| saves.read("best").ok());
        let bytes = kept.and_then(|kept| kept.save.body.try_into().ok());
        self.best = bytes.map(f32::from_le_bytes).filter(|best| best.is_finite());
        Ok(())
    }

    fn listen(&mut self, input: &Input, delta: f32, orders: &mut Orders) {
        self.actions.update(input, delta);
        self.pointer.read(input, self.size, delta);
        if input.pressed(Key::Escape) {
            self.open = !self.open;
        }
        let [x, up] = self.actions.plane(WALK);
        orders.walk = self.bot.unwrap_or(vec2(x, -up));
        orders.restart |= std::mem::take(&mut self.restart);
        orders.leave |= self.leave;
    }

    fn draw(&mut self, game: &Match, moment: &Moment<'_>) -> Result<Flow> {
        let score = game.score()?;
        let won = game.is_won().then_some(score.seconds);
        self.bell.0.store(score.goals, Ordering::Relaxed);
        if let (Some(seconds), false) = (won, self.open) {
            self.keep(seconds)?;
            self.open = true;
        }
        if self.bot.is_some() {
            self.bot = Some(tries::player(game)?);
        }
        let Some(mut painter) = self.painter.take() else {
            return Ok(Flow::Exit);
        };
        let pixels = moment.window.size();
        self.size = pixels.map(|side| side as f32);
        let size = pixels.map(|side| side as f32);
        let view = View {
            middle: vec2(size[0], size[1]) * 0.5,
            scale: (size[0] / 24.0).min(size[1] / 13.0),
        };
        painter.begin();
        painter.rect([0.0, 0.0, size[0], size[1]], [38, 70, 44, 255]);
        painter.rect(view.rect(-FIELD, FIELD), [62, 122, 70, 255]);
        let goal = view.rect(vec2(FIELD.x, -GOAL), vec2(FIELD.x + 0.8, GOAL));
        painter.rect(goal, [230, 230, 235, 255]);
        for (ball, spot) in game.balls().filter(|(ball, _)| !ball.scored) {
            let shade = 255 - ball.body as u8 * 12;
            disc(
                &mut painter,
                &view,
                spot.between(moment.part),
                BALL,
                [shade, shade, 240, 255],
            );
        }
        let player = score.player.between(moment.part);
        disc(&mut painter, &view, player, PLAYER, [214, 92, 60, 255]);
        let text = format!("{} goals   {:.1} s", score.goals, score.seconds);
        let tall = (size[1] / 28.0) as u16;
        painter.text(&text, [tall as f32, tall as f32 * 0.5], tall, [255; 4], size[0])?;
        if self.open {
            self.menu(&mut painter, size, won);
        }
        let shown = self.bot.is_some() && moment.steps >= SHORT;
        if shown {
            let folder = PathBuf::from(".cache/kickabout");
            std::fs::create_dir_all(&folder).map_err(Error::wrap("kickabout.folder", "create"))?;
            save_png(&folder.join("window.png"), pixels, &painter.picture(pixels)?)?;
        }
        painter.present(pixels)?;
        self.painter = Some(painter);
        Ok(if shown { Flow::Exit } else { Flow::Continue })
    }

    fn finish(&mut self, game: &mut Match) -> Result<()> {
        println!("{} goals", game.score()?.goals);
        self.sound = None;
        self.saves = None;
        Ok(())
    }

    fn halted(&self) -> bool {
        self.open && !self.restart && !self.leave
    }

    fn menu_open(&self) -> Option<bool> {
        Some(self.open)
    }

    fn buttons(&self) -> &Layout {
        if self.open {
            MENU_BUTTONS
        } else {
            &[(Button::Start, Key::Escape)]
        }
    }
}
