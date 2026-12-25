#[path = "support/shown.rs"]
mod shown;
mod support;

use shown::{FONTS, Shown, asked, facing, number};
use std::sync::Arc;
use std::time::Instant;
use support::{block, colored, floor, place, single};
use thrust_audio::{Clip, Limits, Listener, Output, Sound, SoundId, Space};
use thrust_core::math::{Affine3A, Quat, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_platform::{Flow, Host, Input, Key, Window, WindowConfig};
use thrust_render::{Board, Canvas, Environment, SceneDesc};
use thrust_video::{Movie, MovieDesc, Reel};

const DELTA: f32 = 1.0 / 60.0;
const FRAMES: u32 = 300;
const TELLY: Vec3 = vec3(0.0, 1.3, 0.0);
const WIDE: f32 = 2.4;
const EDGE: f32 = 0.05;

struct Speaker {
    output: Output,
    space: Space,
    clip: Arc<Clip>,
    playing: Option<SoundId>,
}

struct Game {
    shown: Option<Shown>,
    movie: Movie,
    canvas: Canvas,
    speaker: Option<Speaker>,
    time: f64,
    paused: bool,
    last: Instant,
    drawn: u32,
    painted: u32,
    worst: f64,
}

fn asked_file(name: &str) -> Option<String> {
    std::env::args().find_map(|word| word.strip_prefix(name).map(str::to_owned))
}

fn read(path: &str) -> Result<Vec<u8>> {
    std::fs::read(path).map_err(Error::wrap("video.example", path))
}

fn scene(tall: f32) -> SceneDesc {
    let frame = vec3(WIDE * 0.5 + EDGE, tall * 0.5 + EDGE, 0.04);
    SceneDesc {
        materials: vec![
            colored([0.05, 0.05, 0.055], 0.35),
            colored([0.42, 0.42, 0.41], 0.7),
        ],
        meshes: vec![
            single(0, block(frame)),
            floor(1, 30.0),
            single(0, block(vec3(0.05, 0.4, 0.05))),
        ],
        instances: vec![
            place(0, TELLY - Vec3::Z * 0.045),
            place(1, Vec3::ZERO),
            place(2, vec3(0.0, 0.3, -0.06)),
        ],
        ..SceneDesc::default()
    }
}

impl Game {
    fn new() -> Result<Self> {
        let clip = asked_file("--clip=");
        let bytes = match &clip {
            Some(path) => read(path)?,
            None => include_bytes!("../../thrust-video/tests/count.ivf").to_vec(),
        };
        let reel = Reel::new(bytes)?;
        let size = reel.size();
        let font = FONTS.iter().find_map(|path| std::fs::read(path).ok());
        let font = font.ok_or_else(|| Error::new("video.example", "no font"))?;
        Ok(Self {
            shown: None,
            movie: Movie::new(
                reel,
                &MovieDesc {
                    looped: true,
                    ..MovieDesc::default()
                },
            )?,
            canvas: Canvas::new(&font, size)?,
            speaker: None,
            time: 0.0,
            paused: false,
            last: Instant::now(),
            drawn: 0,
            painted: 0,
            worst: 0.0,
        })
    }

    fn tall(&self) -> f32 {
        let [width, height] = self.movie.reel().size().map(|side| side as f32);
        WIDE * height / width
    }

    fn listen(&mut self) -> Result<()> {
        if let Some(path) = asked_file("--sound=") {
            let clip = Arc::new(Clip::from_wav(&read(&path)?)?);
            let (space, mixer) = Space::new(Limits::default());
            self.speaker = Some(Speaker {
                output: Output::start(mixer)?,
                space,
                clip,
                playing: None,
            });
        }
        Ok(())
    }

    fn speak(&mut self, eye: Vec3, delta: f32) -> Result<()> {
        let Some(speaker) = &mut self.speaker else {
            return Ok(());
        };
        speaker.output.set_playing(!self.paused)?;
        let start = (self.time % self.movie.reel().seconds()) as f32;
        let silent = speaker.playing.is_none_or(|sound| !speaker.space.playing(sound));
        if silent && start < speaker.clip.seconds() {
            let sound = Sound {
                position: TELLY,
                near: 2.0,
                doppler: false,
                ..Sound::default()
            };
            speaker.playing = speaker.space.play_from(&speaker.clip, sound, start);
        }
        speaker.space.listener = Listener {
            position: eye,
            ..Listener::default()
        };
        speaker.space.update(delta, &());
        Ok(())
    }

    fn play(&mut self, shown: &mut Shown, window: Option<&Window>, input: &Input, delta: f32) -> Result<()> {
        self.paused ^= input.pressed(Key::Up);
        if !self.paused {
            self.time += f64::from(delta);
        }
        let start = Instant::now();
        let turned = match window {
            Some(_) => self.movie.show(self.time)?,
            None => self.movie.wait(self.time)?,
        };
        if turned && let Some(pixels) = self.movie.pixels() {
            self.canvas.copy(pixels, self.movie.reel().size(), [0, 0]);
            let tall = self.tall();
            let renderer = &mut shown.renderer;
            renderer.paint_board(&mut shown.gpu, 0, &self.canvas)?;
            renderer.place_board(
                0,
                Some(Board {
                    transform: Affine3A::from_rotation_translation(Quat::IDENTITY, TELLY),
                    size: [WIDE, tall],
                    opacity: 1.0,
                }),
            )?;
            self.painted += 1;
            self.worst = self.worst.max(start.elapsed().as_secs_f64() * 1e3);
        }
        let eye = vec3(1.4, 1.5, 3.0);
        self.speak(eye, delta)?;
        if window.is_some() {
            shown.lines(&["Space stops and goes on   Esc quit"]);
        }
        let look = facing((TELLY - eye).normalize(), Vec3::Y);
        let environment = Environment {
            hour: 9.0,
            cloud_cover: 0.3,
            ..Environment::default()
        };
        shown.draw(window, (eye, look), &environment, delta)
    }
}

impl Host for Game {
    fn start(&mut self, window: &Window) -> Result<()> {
        self.shown = Some(Shown::new(Some(window), "video", &scene(self.tall()))?);
        self.listen()?;
        self.last = Instant::now();
        Ok(())
    }

    fn frame(&mut self, window: &Window, input: &Input) -> Result<Flow> {
        let Some(mut shown) = self.shown.take() else {
            return Ok(Flow::Exit);
        };
        let delta = self.last.elapsed().as_secs_f32().min(0.05);
        self.last = Instant::now();
        if shown.follow(window)? {
            self.play(&mut shown, Some(window), input, delta)?;
            self.drawn += 1;
        }
        let done = number("--frames=") == Some(self.drawn);
        if done {
            println!(
                "{} pictures in {:.2} s, {:.2} ms at most",
                self.painted, self.time, self.worst
            );
        }
        self.shown = Some(shown);
        Ok(if done { Flow::Exit } else { Flow::Continue })
    }
}

fn check() -> Result<()> {
    let mut game = Game::new()?;
    let mut shown = Shown::new(None, "video", &scene(game.tall()))?;
    let input = Input::default();
    for frame in 0..FRAMES {
        game.play(&mut shown, None, &input, DELTA)?;
        if [60, 280].contains(&frame) {
            shown.save(&format!("video-{frame:03}"))?;
        }
    }
    println!("{} pictures in {:.2} s", game.painted, game.time);
    shown.finish()
}

fn main() -> Result<()> {
    if asked("--check") {
        return check();
    }
    let config = WindowConfig {
        title: "Thrust video".into(),
        width: 1600,
        height: 900,
    };
    thrust_platform::run(config, &mut Game::new()?)
}
