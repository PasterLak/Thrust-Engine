mod support;

use support::layers::{balls, shot};
use support::{Stage, Timing, asked, cache, difference};
use thrust_core::{Error, Result};
use thrust_gl::{OpenGl, Quality, SurfaceShader};
use thrust_platform::{GlConfig, GlContext, GlFlavor};

const LAVA: SurfaceShader = SurfaceShader::new(
    "lava",
    "void dressSurface(inout Dress dress) {
    vec2 p = dress.uv * vec2(14.0, 8.0);
    float slow = dress.time * surface.values[0].w;
    float crust = fbm(p + fbm(p * 0.7 + slow) * 1.6);
    float crack = ramp(0.5, 0.36, crust);
    dress.color = mix(vec3(0.03, 0.025, 0.024), vec3(0.1, 0.02, 0.0), crack);
    dress.glow = surface.values[0].xyz * crack * crack * (0.7 + 0.3 * sin(slow * 4.0 + crust * 20.0));
    dress.roughness = 0.9;
}",
);

const MARBLE: SurfaceShader = SurfaceShader::new(
    "marble",
    "void dressSurface(inout Dress dress) {
    vec3 p = dress.place * 1.4;
    float bent = fbm(p.xy * 1.7 + p.z) * 5.0 + fbm(p.zy * 3.1) * 2.5;
    float vein = pow(1.0 - abs(sin(p.x * 1.3 + p.y * 2.1 + bent)), 7.0);
    dress.color = mix(vec3(0.75, 0.73, 0.7), vec3(0.09, 0.11, 0.1), vein * 0.85);
    dress.metal = 0.0;
    dress.roughness = 0.12 + vein * 0.2;
}",
);

const RUST: SurfaceShader = SurfaceShader::new(
    "rust",
    "void dressSurface(inout Dress dress) {
    float spots = fbm(dress.uv * vec2(22.0, 13.0)) + 0.35 * fbm(dress.uv * vec2(90.0, 55.0)) - dress.normal.y * 0.12;
    float eaten = ramp(surface.values[0].x, surface.values[0].x + 0.06, spots);
    vec3 brown = mix(vec3(0.16, 0.045, 0.015), vec3(0.34, 0.13, 0.04), valueNoise(dress.uv * 160.0));
    dress.color = mix(vec3(0.62, 0.64, 0.66), brown, eaten);
    dress.metal = 1.0 - eaten;
    dress.roughness = mix(0.22, 0.95, eaten);
}",
);

const SHIELD: SurfaceShader = SurfaceShader::new(
    "shield",
    "void dressSurface(inout Dress dress) {
    vec2 p = dress.uv * vec2(26.0, 14.0);
    vec2 cell = vec2(1.0, 1.7320508);
    vec2 a = mod(p, cell) - cell * 0.5;
    vec2 b = mod(p - cell * 0.5, cell) - cell * 0.5;
    vec2 c = abs(dot(a, a) < dot(b, b) ? a : b);
    float edge = ramp(0.4, 0.49, max(c.x, dot(c, vec2(0.5, 0.8660254))));
    float wave = pow(0.5 + 0.5 * sin(dress.place.y * 6.0 - dress.time * 3.0), 8.0);
    float rim = pow(1.0 - abs(dot(dress.normal, dress.view)), 3.0);
    dress.color = vec3(0.01, 0.02, 0.04);
    dress.glow = surface.values[0].xyz * (edge * (0.25 + wave * 2.0) + rim * 0.8);
    dress.metal = 0.0;
    dress.roughness = 0.2;
}",
);

const CARBON: SurfaceShader = SurfaceShader::new(
    "carbon",
    "void dressSurface(inout Dress dress) {
    vec2 p = dress.uv * vec2(80.0, 40.0);
    vec2 cell = floor(p);
    bool over = mod(cell.x + floor(cell.y * 0.5) * 2.0 + cell.y, 4.0) < 2.0;
    vec2 part = fract(p) - 0.5;
    float bulge = over ? part.x : part.y;
    dress.normal += cross(dress.normal, vec3(0.0, 1.0, 0.0)) * (over ? bulge * 0.7 : 0.0) + vec3(0.0, over ? 0.0 : bulge * 0.7, 0.0);
    dress.color = vec3(over ? 0.035 : 0.018);
    dress.metal = 0.0;
    dress.roughness = 0.32;
}",
);

const MOSS: SurfaceShader = SurfaceShader::new(
    "moss",
    "void dressSurface(inout Dress dress) {
    float rough = fbm(dress.uv * vec2(18.0, 10.0));
    float grown = ramp(0.35, 0.6, dress.normal.y * 0.7 + rough * 0.6);
    vec3 stone = vec3(0.2, 0.19, 0.18) * (0.6 + 0.8 * fbm(dress.uv * vec2(60.0, 30.0)));
    vec3 green = mix(vec3(0.05, 0.1, 0.015), vec3(0.16, 0.2, 0.03), valueNoise(dress.uv * 220.0));
    dress.color = mix(stone, green, grown);
    dress.normal += (vec3(valueNoise(dress.uv * 180.0), 0.5, valueNoise(dress.uv * 180.0 + 9.0)) - 0.5) * grown * 0.6;
    dress.roughness = 0.95;
    dress.shade *= 0.7 + 0.3 * grown;
}",
);

const TILES: SurfaceShader = SurfaceShader::new(
    "tiles",
    "void dressSurface(inout Dress dress) {
    vec2 p = dress.place.xz * 0.8;
    vec2 cell = floor(p);
    vec2 part = abs(fract(p) - 0.5);
    float gap = ramp(0.47, 0.485, max(part.x, part.y)) * ramp(40.0, 15.0, dress.away);
    float dark = mod(cell.x + cell.y, 2.0);
    dress.color = mix(mix(vec3(0.42, 0.4, 0.37), vec3(0.07, 0.075, 0.08), dark), vec3(0.03), gap) * (0.85 + 0.3 * hash21(cell));
    dress.roughness = mix(0.14 + 0.1 * hash21(cell + 3.0), 0.9, gap);
}",
);

const BROKEN: SurfaceShader = SurfaceShader::new(
    "broken",
    "void dressSurface(inout Dress dress) {\n    dress.colour = vec3(1.0);\n}",
);

fn eight(first: [f32; 4]) -> [f32; 8] {
    let mut values = [0.0; 8];
    values[..4].copy_from_slice(&first);
    values
}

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
    let looks = [
        (TILES, [0.0; 4]),
        (LAVA, [9.0, 2.2, 0.25, 0.15]),
        (MARBLE, [0.0; 4]),
        (RUST, [0.62, 0.0, 0.0, 0.0]),
        (SHIELD, [0.3, 1.6, 4.0, 0.0]),
        (CARBON, [0.0; 4]),
        (MOSS, [0.0; 4]),
        (RUST, [0.45, 0.0, 0.0, 0.0]),
    ];
    for (shader, _) in &looks {
        stage.renderer.add_surface_shader(shader)?;
    }
    let dress = |stage: &mut Stage<OpenGl>| {
        let mut looks = looks.iter().enumerate();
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
    for material in 0..looks.len() {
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
