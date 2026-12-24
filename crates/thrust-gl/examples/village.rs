mod support;

use support::scene::{shots, village, write_textures};
use support::{Stage, Timing, asked, cache};
use thrust_core::Result;
use thrust_gl::Quality;
use thrust_platform::GlFlavor;

fn main() -> Result<()> {
    let phone = asked("--phone");
    let (quality, level) = if phone {
        (Quality::phone(), "phone")
    } else {
        (Quality::desktop(), "desktop")
    };
    let (flavor, interface) = if asked("--es") {
        (GlFlavor::Embedded, "es")
    } else {
        (GlFlavor::Desktop, "gl")
    };
    let measured = asked("--measure");
    let folder = cache("gl-village")?;
    write_textures(&folder)?;
    let mut stage = Stage::new(folder, flavor, quality, !measured)?;
    println!("{}, {level} quality", stage.renderer.device_name()?);
    stage.load(&village(20_000, 600))?;
    println!(
        "memory {:?}, texture side {}",
        stage.renderer.memory(),
        stage.renderer.texture_side()
    );
    for shot in shots() {
        (stage.eye, stage.target, stage.environment) = (shot.eye, shot.target, shot.environment);
        stage.frame = 0;
        if measured {
            let mut timing = Timing::default();
            for frame in 0..460 {
                stage.draw((frame >= 60).then_some(&mut timing))?;
            }
            timing.report(shot.name);
            println!("  {:?}", stage.renderer.stats());
        } else {
            for _ in 0..3 {
                stage.draw(None)?;
            }
            stage.picture(&format!(
                "{}-{interface}-{level}{}",
                shot.name,
                if asked("--etc2") { "-etc2" } else { "" }
            ))?;
        }
    }
    stage.finish()
}
