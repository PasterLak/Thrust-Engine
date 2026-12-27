mod game;
mod own_loop;
mod show;
mod tries;

use game::Match;
use show::Pitch;
use thrust_app::{App, Steps};
use thrust_core::Result;
use thrust_platform::WindowConfig;

const RATE: f32 = 60.0;

fn main() -> Result<()> {
    let words = thrust_platform::arguments();
    let asked = |wanted: &str| words.iter().any(|word| word == wanted);
    if asked("try") {
        return tries::compare();
    }
    let config = WindowConfig {
        title: "Kickabout".into(),
        width: 1280,
        height: 720,
    };
    let mut pitch = Pitch::new(asked("short"));
    if asked("own-loop") {
        return own_loop::run(config, &mut pitch);
    }
    let mut app = App::new(Match::new()?, Steps::new(RATE)?);
    thrust_app::run(config, &mut app, &mut pitch)
}
