mod support;

use support::layers::{balls, shot};
use support::looks::{LOOKS, eight};
use support::{Stage, Timing, asked, cache, difference};
use thrust_core::{Error, Result};
use thrust_gl::{OpenGl, Quality, SurfaceShader};
use thrust_platform::{GlConfig, GlContext, GlFlavor};

const BROKEN: SurfaceShader = SurfaceShader::new(
    "broken",
    "void dressSurface(inout Dress dress) {\n    dress.colour = vec3(1.0);\n}",
);

fn main() -> Result<()> {
    let context = GlContext::offscreen(GlConfig {
        flavor: if asked("--es") {
            GlFlavor::Embedded
        } else {
            GlFlavor::Desktop
        },
        debug: !asked("--measure"),
        vertical_sync: false,
    })?;
    let mut stage = Stage::<OpenGl>::new(cache("gl-surfaces")?, context, Quality::desktop())?;
    stage.load(&balls(0.0))?;
    let shot = shot("plain");
    (stage.eye, stage.target, stage.environment) = (shot.eye, shot.target, shot.environment);
    let measure = |stage: &mut Stage<OpenGl>, name: &str| -> Result<()> {
        if asked("--measure") {
            let mut timing = Timing::default();
            (0..400).try_for_each(|_| stage.draw(Some(&mut timing)))?;
            timing.report(name);
        }
        Ok(())
    };
    let plain = stage.picture("plain")?;
    measure(&mut stage, "plain")?;
    for ((name, source), _) in LOOKS {
        stage
            .renderer
            .add_surface_shader(&SurfaceShader::new(name, source))?;
    }
    let dress = |stage: &mut Stage<OpenGl>| {
        let mut looks = LOOKS.iter().enumerate();
        looks.try_for_each(|(id, (_, values))| stage.renderer.dress(id, Some(id), eight(*values)))
    };
    dress(&mut stage)?;
    stage.draw(None)?;
    let dressed = stage.picture("dressed")?;
    measure(&mut stage, "dressed")?;
    println!("dressed against plain {:.2} of 255", difference(&plain, &dressed));
    let Err(error) = stage.renderer.add_surface_shader(&BROKEN) else {
        return Err(Error::new("surfaces.broken", "a broken shader was accepted"));
    };
    println!("{}", error.to_string().lines().next().unwrap_or_default());
    for material in 0..LOOKS.len() {
        stage.renderer.dress(material, None, [0.0; 8])?;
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
    dress(&mut stage)?;
    stage.draw(None)?;
    println!(
        "after a change of quality {:.2}",
        difference(&dressed, &stage.picture("quality")?)
    );
    stage.finish()
}
