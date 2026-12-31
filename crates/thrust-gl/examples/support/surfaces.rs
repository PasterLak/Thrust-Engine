use super::layers::{balls, shot};
use super::looks::{LOOKS, eight};
use super::{Stage, Timing, asked, difference};
use thrust_core::{Error, Result};
use thrust_raster::{Backend, MaterialId, Quality, SceneHost, SurfaceShader};

const BROKEN: SurfaceShader = SurfaceShader::new(
    "broken",
    "void dressSurface(inout Dress dress) {\n    dress.colour = vec3(1.0);\n}",
);

fn dress<B: Backend>(stage: &mut Stage<B>) -> Result<()> {
    let mut looks = LOOKS.iter().enumerate();
    looks.try_for_each(|(id, (_, values))| stage.renderer.dress(MaterialId(id), Some(id), eight(*values)))
}

fn learn<B: Backend>(stage: &mut Stage<B>) -> Result<()> {
    for ((name, source), _) in LOOKS {
        let shader = SurfaceShader::new(name, source);
        stage.renderer.add_surface_shader(&shader)?;
    }
    Ok(())
}

pub fn picture<B: Backend>(stage: &mut Stage<B>, suffix: &str) -> Result<Vec<u8>> {
    stage.load(&balls(0.0))?;
    let shot = shot("plain");
    (stage.eye, stage.target, stage.environment) = (shot.eye, shot.target, shot.environment);
    learn(stage)?;
    dress(stage)?;
    stage.draw(None)?;
    stage.picture(&format!("dressed-{suffix}"))
}

pub fn run<B: Backend>(stage: &mut Stage<B>) -> Result<()> {
    stage.load(&balls(0.0))?;
    let shot = shot("plain");
    (stage.eye, stage.target, stage.environment) = (shot.eye, shot.target, shot.environment);
    let measure = |stage: &mut Stage<B>, name: &str| -> Result<()> {
        if asked("--measure") {
            let mut timing = Timing::default();
            (0..400).try_for_each(|_| stage.draw(Some(&mut timing)))?;
            timing.report(name);
        }
        Ok(())
    };
    let plain = stage.picture("plain")?;
    measure(stage, "plain")?;
    learn(stage)?;
    dress(stage)?;
    stage.draw(None)?;
    let dressed = stage.picture("dressed")?;
    measure(stage, "dressed")?;
    println!("dressed against plain {:.2} of 255", difference(&plain, &dressed));
    let Err(error) = stage.renderer.add_surface_shader(&BROKEN) else {
        return Err(Error::new("surfaces.broken", "a broken shader was accepted"));
    };
    println!("{}", error.to_string().lines().next().unwrap_or_default());
    for material in 0..LOOKS.len() {
        stage.renderer.dress(MaterialId(material), None, [0.0; 8])?;
    }
    stage.frame = 0;
    println!(
        "undressed again {:.2}",
        difference(&plain, &stage.picture("undressed")?)
    );
    stage.renderer.change_quality(Quality {
        samples: 1,
        ..Quality::desktop()
    })?;
    stage.load(&balls(0.0))?;
    dress(stage)?;
    stage.draw(None)?;
    println!(
        "after a change of quality {:.2}",
        difference(&dressed, &stage.picture("quality")?)
    );
    stage.finish()
}
