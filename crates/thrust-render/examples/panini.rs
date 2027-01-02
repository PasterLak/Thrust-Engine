mod support;

use std::time::Instant;
use support::hall::{RED, scene};
use support::{SIZE, Stage, Timing, changed, difference};
use thrust_asset::save_png;
use thrust_core::math::{Vec2, Vec3, vec2, vec3};
use thrust_core::{Error, Result};
use thrust_gpu::{BufferId, BufferKind};
use thrust_render::{Lens, Pane, Panes, Settings, SpriteShape, SpritesDesc, Upscaler, View, WorldSprite};

const SPAN: f32 = 2.094_395;
const WIDE: f32 = 2.617_994;
const SETTLE: u32 = 60;
const PATHS: u32 = 64;
const EYE: Vec3 = vec3(0.0, 1.7, 6.0);

struct Show {
    stage: Stage,
    readback: BufferId,
    frame: u32,
}

fn pane(lens: Lens) -> Pane {
    Pane {
        eye: EYE,
        forward: Vec3::NEG_Z,
        up: Vec3::Y,
        lens,
        size: SIZE,
        corner: Some([0; 2]),
    }
}

impl Show {
    fn draw(&mut self, pane: Pane, keep: bool, timing: Option<&mut Timing>) -> Result<()> {
        let view = Panes {
            panes: &[pane],
            time: 0.0,
            delta: 1.0 / 60.0,
            reset: self.frame == 0,
        };
        let start = Instant::now();
        let stage = &mut self.stage;
        let mut commands = stage
            .renderer
            .render_panes(&mut stage.gpu, &view, &stage.environment)?;
        if keep {
            commands.copy_to_buffer(stage.renderer.screen(), self.readback)?;
        }
        commands.submit()?;
        self.frame += 1;
        if let Some(timing) = timing {
            timing.add(start.elapsed().as_secs_f32() * 1000.0, &stage.renderer.stats());
        }
        Ok(())
    }

    fn save(&mut self, name: &str) -> Result<Vec<u8>> {
        self.stage.gpu.wait_idle()?;
        let bytes = (SIZE[0] * SIZE[1] * 4) as usize;
        let pixels = self.stage.gpu.read(self.readback, bytes)?;
        save_png(&self.stage.folder.join(format!("{name}.png")), SIZE, &pixels)?;
        Ok(pixels)
    }

    fn picture(&mut self, lens: Lens, name: &str) -> Result<Vec<u8>> {
        self.frame = 0;
        (0..SETTLE).try_for_each(|_| self.draw(pane(lens), false, None))?;
        self.draw(pane(lens), true, None)?;
        self.save(name)
    }

    fn off_the_paths(&mut self, lens: Lens, quick: &[u8], name: &str) -> Result<f32> {
        self.stage.renderer.trace_paths(true);
        self.frame = 0;
        (0..PATHS).try_for_each(|_| self.draw(pane(lens), false, None))?;
        self.draw(pane(lens), true, None)?;
        self.stage.renderer.trace_paths(false);
        let exact = self.save(name)?;
        Ok(difference(quick, &exact, &vec![true; quick.len() / 4]))
    }

    fn after_a_turn(&mut self, lens: Lens, name: &str) -> Result<Vec<u8>> {
        self.frame = 0;
        for step in (0..=40).rev() {
            let angle = step as f32 * 0.01;
            let turned = Pane {
                forward: vec3(angle.sin(), 0.0, -angle.cos()),
                ..pane(lens)
            };
            self.draw(turned, step == 0, None)?;
        }
        self.save(name)
    }

    fn trail(&mut self, lens: Lens, still: &[u8], name: &str) -> Result<f32> {
        let moved = self.after_a_turn(lens, name)?;
        let trails = changed(still, &moved, 24);
        Ok(trails.iter().filter(|spot| **spot).count() as f32 * 100.0 / trails.len() as f32)
    }

    fn monitor(&mut self, lens: Lens, settings: Settings, turns: bool, name: &str) -> Result<Vec<u8>> {
        let (vertical_fov, strength) = match lens {
            Lens::Panini {
                vertical_fov,
                strength,
            } => (vertical_fov, strength),
            Lens::Perspective { vertical_fov } => (vertical_fov, 0.0),
            _ => return Err(Error::new("panini.example", "a monitor has no such lens")),
        };
        let stage = &mut self.stage;
        let settings = Settings {
            panini: strength,
            ..settings
        };
        stage.renderer.apply(&mut stage.gpu, settings)?;
        for frame in 0..=SETTLE {
            let angle = if turns {
                (SETTLE - frame) as f32 * 0.01
            } else {
                0.0
            };
            let view = View {
                eye: EYE,
                forward: vec3(angle.sin(), 0.0, -angle.cos()),
                vertical_fov,
                time: 0.0,
                delta: 1.0 / 60.0,
                reset: frame == 0,
                debug: 0,
            };
            let mut commands = stage.renderer.render(&mut stage.gpu, &view, &stage.environment)?;
            if frame == SETTLE {
                commands.copy_to_buffer(stage.renderer.screen(), self.readback)?;
            }
            commands.submit()?;
        }
        self.save(name)
    }
}

fn expect(holds: bool, reason: &'static str) -> Result<()> {
    if holds {
        println!("ok {reason}");
        return Ok(());
    }
    Err(Error::new("panini.example", format!("failed: {reason}")))
}

fn red_box(pixels: &[u8]) -> [Vec2; 2] {
    let red = pixels.chunks(4).enumerate().filter(|(_, pixel)| {
        let [r, g, b] = [pixel[0], pixel[1], pixel[2]].map(i32::from);
        r > 120 && r > 3 * g && r > 3 * b
    });
    let spots = red.map(|(index, _)| {
        let index = index as u32;
        vec2((index % SIZE[0]) as f32, (index / SIZE[0]) as f32)
    });
    let empty = (Vec2::INFINITY, Vec2::NEG_INFINITY);
    let (low, high) = spots.fold(empty, |(low, high), spot| {
        (low.min(spot), high.max(spot + Vec2::ONE))
    });
    [(low + high) * 0.5, high - low]
}

fn timings(show: &mut Show, flat: Lens, curved: Lens) -> Result<()> {
    for (name, lens) in [("perspective", flat), ("panini", curved), ("perspective", flat)] {
        show.frame = 0;
        (0..60).try_for_each(|_| show.draw(pane(lens), false, None))?;
        let mut timing = Timing::default();
        for _ in 0..300 {
            show.draw(pane(lens), false, Some(&mut timing))?;
        }
        println!("{name}");
        timing.report(&["gbuffer", "lighting", "filter", "compose"]);
    }
    Ok(())
}

fn against_paths(show: &mut Show, flat: Lens, curved: Lens) -> Result<()> {
    let start = Instant::now();
    let plain = show.picture(flat, "paths-perspective-quick")?;
    let quick = show.picture(curved, "paths-panini-quick")?;
    let usual = show.off_the_paths(flat, &plain, "paths-perspective")?;
    println!("first paths after {:.1} s", start.elapsed().as_secs_f32());
    let apart = show.off_the_paths(curved, &quick, "paths-panini")?;
    println!("second paths after {:.1} s", start.elapsed().as_secs_f32());
    println!("off the path tracer: perspective {usual:.2}, panini {apart:.2}");
    expect(
        apart < usual + 0.5,
        "a Panini picture is as close to the path tracer as perspective",
    )
}

fn shape(show: &mut Show, flat: Lens, curved: Lens) -> Result<()> {
    let everywhere = vec![true; (SIZE[0] * SIZE[1]) as usize];
    let plain = show.picture(flat, "perspective-120")?;
    let weak = show.picture(Lens::panini(SPAN, 0.0, SIZE), "panini-120-0")?;
    let apart = difference(&plain, &weak, &everywhere);
    println!("strength 0 differs from perspective by {apart:.2}");
    expect(apart < 0.5, "strength 0 is the perspective picture")?;
    show.picture(Lens::panini(SPAN, 0.5, SIZE), "panini-120-half")?;
    let quick = show.picture(curved, "panini-120")?;
    let [center, sides] = red_box(&quick);
    let [_, stretched] = red_box(&plain);
    let output = vec2(SIZE[0] as f32, SIZE[1] as f32);
    let place = pane(curved).place(RED).unwrap_or(Vec2::ZERO) * output;
    println!("red ball at {center}, expected {place}");
    println!("its sides: panini {sides}, perspective {stretched}");
    expect(
        center.distance(place) < 3.0,
        "a ball is where Pane::place expects it",
    )?;
    expect(
        (sides.x / sides.y - 1.0).abs() < 0.08 && stretched.x / stretched.y > 1.3,
        "a ball near the edge stays round",
    )?;
    Ok(())
}

fn motion(show: &mut Show, flat: Lens, curved: Lens) -> Result<()> {
    let everywhere = vec![true; (SIZE[0] * SIZE[1]) as usize];
    let plain = show.picture(flat, "still-perspective")?;
    let quick = show.picture(curved, "still-panini")?;
    let usual = show.trail(flat, &plain, "turned-perspective")?;
    let bent = show.trail(curved, &quick, "turned-panini")?;
    println!("after a turn: {usual:.2} % of perspective is off, {bent:.2} % of panini");
    expect(bent < usual * 1.25, "history follows a turning camera")?;
    let ends = [vec3(-4.0, 3.2, 4.6), vec3(4.0, 0.9, 4.4)];
    show.stage
        .renderer
        .lines()
        .line(ends[0], ends[1], [255, 220, 0, 255]);
    show.draw(pane(curved), true, None)?;
    let whole = show.save("line-whole")?;
    let pieces = (0..=128).map(|step| ends[0].lerp(ends[1], step as f32 / 128.0));
    show.stage.renderer.lines().path(pieces, [255, 220, 0, 255]);
    show.draw(pane(curved), true, None)?;
    let parts = show.save("line-pieces")?;
    let count = |a: &[u8], b: &[u8]| changed(a, b, 90).iter().filter(|spot| **spot).count();
    let (drawn, off) = (count(&quick, &whole), count(&whole, &parts));
    println!("a line covers {drawn} pixels, {off} differ from one of short pieces");
    expect(
        drawn > 800 && off * 10 < drawn,
        "a long line bends with the picture",
    )?;
    let single = show.monitor(curved, Settings::default(), false, "panini-120-monitor")?;
    let apart = difference(&quick, &single, &everywhere);
    println!("the simple view differs from the pane by {apart:.2}");
    expect(apart < 2.0, "Settings::panini gives the same picture")?;
    let stage = &mut show.stage;
    stage.renderer.apply(&mut stage.gpu, Settings::default())
}

fn glowing(show: &mut Show, curved: Lens) -> Result<()> {
    let without = show.picture(curved, "still")?;
    let stage = &mut show.stage;
    stage.renderer.set_sprites(
        &mut stage.gpu,
        &SpritesDesc {
            limit: 1,
            noise_side: 1,
            noise: &[128; 4],
            glow: 1.0,
        },
    )?;
    let middle = RED + (EYE - RED).normalize() * 0.7;
    let sprites = stage.renderer.sprites();
    let sprites = sprites.ok_or_else(|| Error::new("panini.example", "no sprites"))?;
    sprites.push(WorldSprite {
        position: middle.to_array(),
        size: 0.3,
        color: [0.1, 1.0, 0.1],
        opacity: 1.0,
        axis: [1.0, 0.0, 0.0, 0.0],
        shape: SpriteShape::Glow as u32,
        seed: 0.0,
        age: 0.0,
        heat: 1.0,
    });
    for step in 0..=20 {
        show.draw(pane(curved), step == 20, None)?;
    }
    let with = show.save("sprite")?;
    let place = pane(curved).place(middle).unwrap_or(Vec2::ZERO) * vec2(SIZE[0] as f32, SIZE[1] as f32);
    let greener = without.chunks(4).zip(with.chunks(4)).enumerate();
    let shown: Vec<u8> = greener
        .flat_map(|(index, (before, after))| {
            let index = index as u32;
            let spot = vec2((index % SIZE[0]) as f32, (index / SIZE[0]) as f32);
            let lit = after[1] > before[1].saturating_add(24) && spot.distance(place) < 90.0;
            [u8::from(lit) * 255, 0, 0, 255]
        })
        .collect();
    let [center, sides] = red_box(&shown);
    println!("sprite at {center}, expected {place}, its sides {sides}");
    let round = (sides.x / sides.y - 1.0).abs() < 0.12;
    expect(
        round && center.distance(place) < 6.0,
        "a sprite near the edge stays round",
    )
}

fn enlarged(show: &mut Show, flat: Lens, curved: Lens) -> Result<()> {
    let everywhere = vec![true; (SIZE[0] * SIZE[1]) as usize];
    let modes = [
        Upscaler::BuiltIn,
        Upscaler::DlssQuality,
        Upscaler::FsrQuality,
        Upscaler::XessQuality,
    ];
    let whole = [flat, curved].map(|lens| show.monitor(lens, Settings::default(), false, "enlarged-whole"));
    for upscaler in modes {
        let settings = Settings {
            upscaler,
            scale: (upscaler == Upscaler::BuiltIn).then_some(0.667),
            ..Settings::default()
        };
        let mut off = [[0.0; 2]; 2];
        let mut missing = None;
        for (index, (lens, whole)) in [flat, curved].into_iter().zip(&whole).enumerate() {
            let whole = whole.as_ref().map_err(Clone::clone)?;
            for turns in [false, true] {
                let name = format!("enlarged-{upscaler:?}-{index}-{turns}");
                match show.monitor(lens, settings, turns, &name) {
                    Ok(picture) => off[index][usize::from(turns)] = difference(whole, &picture, &everywhere),
                    Err(error) => missing = Some(error),
                }
            }
        }
        if let Some(error) = missing {
            println!("{upscaler:?} not tried: {}", error.message);
            continue;
        }
        let [usual, bent] = off;
        println!("{upscaler:?}: still and after a turn, perspective {usual:.2?}, panini {bent:.2?}");
        expect(
            bent[0] < usual[0] * 1.25 + 0.1 && bent[1] < usual[1] * 1.25 + 0.1,
            "a smaller picture is enlarged as well as perspective",
        )?;
    }
    let stage = &mut show.stage;
    stage.renderer.apply(&mut stage.gpu, Settings::default())
}

fn wide(show: &mut Show) -> Result<()> {
    let tan = (WIDE * 0.5).tan() * SIZE[1] as f32 / SIZE[0] as f32;
    let wide = Lens::Perspective {
        vertical_fov: 2.0 * tan.atan(),
    };
    show.picture(wide, "perspective-150")?;
    show.picture(Lens::panini(WIDE, 1.0, SIZE), "panini-150")?;
    let half_turn = Lens::Panini {
        vertical_fov: 1.8,
        strength: 1.0,
    };
    let refused = show.draw(pane(half_turn), false, None);
    expect(refused.is_err(), "a picture of half a turn is refused")
}

fn main() -> Result<()> {
    let mut stage = Stage::new("panini")?;
    stage.load(&scene())?;
    let bytes = u64::from(SIZE[0] * SIZE[1] * 4);
    let readback = stage.gpu.create_buffer(bytes, BufferKind::Readback)?;
    let mut show = Show {
        stage,
        readback,
        frame: 0,
    };
    let vertical_fov = 2.0 * ((SPAN * 0.5).tan() * SIZE[1] as f32 / SIZE[0] as f32).atan();
    let flat = Lens::Perspective { vertical_fov };
    let curved = Lens::panini(SPAN, 1.0, SIZE);
    if std::env::args().any(|argument| argument == "timings") {
        return timings(&mut show, flat, curved);
    }
    let parts = ["shape", "motion", "sprite", "wide", "enlarged", "paths"];
    let chosen = std::env::args().find(|argument| parts.contains(&argument.as_str()));
    for part in parts {
        if chosen.as_deref().is_some_and(|chosen| chosen != part) {
            continue;
        }
        match part {
            "shape" => shape(&mut show, flat, curved)?,
            "motion" => motion(&mut show, flat, curved)?,
            "sprite" => glowing(&mut show, curved)?,
            "wide" => wide(&mut show)?,
            "enlarged" => enlarged(&mut show, flat, curved)?,
            _ => against_paths(&mut show, flat, curved)?,
        }
    }
    show.stage.finish()
}
