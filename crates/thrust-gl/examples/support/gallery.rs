use super::layers::balls;
use super::scene::{ball, placed};
use super::{Stage, cache, effects, landing, lighting, solar, splats, surfaces};
use thrust_core::math::{Affine3A, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_platform::system_font;
use thrust_raster::{
    Backend, Beam, Board, Haze, Material, MaterialFlags, MaterialId, Motion, Overlay, Quality, SceneDesc,
    SceneHost, SceneMesh, Studio,
};

pub const NAMES: [&str; 23] = [
    "effects",
    "overlay",
    "roofs",
    "studio",
    "contact shadows",
    "soft shadows",
    "light shafts",
    "motion blur",
    "color grading",
    "own shaders",
    "splats",
    "moon in the sky",
    "earth from orbit",
    "moon",
    "earth",
    "jupiter",
    "saturn",
    "neptune",
    "sun",
    "ground from orbit",
    "ground from the clouds",
    "ground at 150 m",
    "ground at 1.8 m",
];

fn canvas(size: [u32; 2]) -> Result<Overlay> {
    let font = system_font().ok_or_else(|| Error::new("compare.font", "this system has no font"))?;
    let mut canvas = Overlay::new(&font, size)?;
    canvas.clear([20, 60, 120, 90]);
    canvas.round([20.0, 20.0, 200.0, 60.0], 12.0, [240, 200, 60, 230]);
    canvas.text("Metal", [40.0, 64.0], 40.0, [10, 10, 10, 255]);
    Ok(canvas)
}

fn pit() -> SceneDesc {
    let flagged = |color, flags| Material {
        color,
        flags,
        roughness: 0.8,
        emissive: 1.0,
        ..Material::default()
    };
    let mut desc = balls(0.0);
    let looks = [
        flagged([0.9, 0.5, 0.2], MaterialFlags::GLOW),
        flagged([0.5; 3], MaterialFlags::PIT),
        flagged([0.2, 0.6, 1.0], MaterialFlags::VEIL),
        Material {
            albedo: Some("brick.png".into()),
            ..flagged([0.3, 0.8, 0.4], MaterialFlags::PORTAL)
        },
        flagged([0.05; 3], MaterialFlags::SHELL),
    ];
    for (index, look) in looks.into_iter().enumerate() {
        let mesh = desc.meshes.len();
        desc.meshes.push(SceneMesh {
            parts: vec![(MaterialId(desc.materials.len()), ball(32))],
            flexible: false,
        });
        desc.materials.push(look);
        let place = vec3(index as f32 * 2.2 - 4.4, 1.0, 3.0);
        desc.instances.push(placed(mesh, place, 0.4, 0.8, Motion::Still));
    }
    desc
}

fn studio() -> Studio {
    Studio {
        sky: vec3(0.55, 0.6, 0.7),
        ambient: Vec3::splat(0.4),
        light_direction: vec3(0.4, 0.8, 0.45).normalize(),
        light_color: Vec3::splat(1.2),
        exposure: 1.0,
        haze: Haze {
            color: vec3(0.6, 0.7, 0.9),
            height: 0.5,
            density: 0.3,
        },
        beam: Beam {
            base: vec3(-3.0, 0.0, -4.0),
            height: 6.0,
            radius: 0.8,
            color: vec3(0.3, 0.5, 0.9),
        },
        ..Studio::default()
    }
}

pub fn pictures<B: Backend>(stage: &mut Stage<B>, name: &str) -> Result<Vec<Vec<u8>>> {
    let mut output = Vec::new();
    stage.folder = cache("metal-compare")?;
    effects::stand(stage);
    stage.renderer.paint_board(0, &canvas([240, 100])?)?;
    stage.renderer.place_board(
        0,
        Some(Board {
            transform: Affine3A::from_translation(vec3(1.6, 1.9, 0.6)),
            size: [1.2, 0.5],
            opacity: 0.8,
        }),
    )?;
    output.push(effects::show(
        stage,
        &format!("effects-{name}"),
        effects::quality(),
        [true; 2],
    )?);
    stage.renderer.show_overlay(Some(&canvas([640, 360])?))?;
    output.push(stage.picture(&format!("overlay-{name}"))?);
    stage.renderer.show_overlay(None)?;
    stage.renderer.place_board(0, None)?;
    let roofs = Quality {
        roofs: true,
        ..effects::quality()
    };
    output.push(effects::show(stage, &format!("roofs-{name}"), roofs, [true; 2])?);
    stage.renderer.change_quality(Quality {
        studio: true,
        ..Quality::desktop()
    })?;
    stage.renderer.set_studio(studio());
    stage.load(&pit())?;
    (stage.eye, stage.target) = (vec3(0.0, 2.4, 10.5), vec3(0.0, 1.0, 0.0));
    for _ in 0..3 {
        stage.draw(None)?;
    }
    output.push(stage.picture(&format!("studio-{name}"))?);
    let (eye, target, environment) = (stage.eye, stage.target, stage.environment);
    output.extend(lighting::pictures(stage, name)?);
    stage.renderer.change_quality(Quality::desktop())?;
    output.push(surfaces::picture(stage, name)?);
    output.push(splats::picture(stage, name)?);
    (stage.eye, stage.target, stage.environment) = (eye, target, environment);
    output.extend(solar::pictures(stage, name)?);
    output.extend(landing::pictures(stage, name)?);
    Ok(output)
}
