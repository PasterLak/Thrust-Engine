use std::hint::black_box;
use std::sync::Arc;
use std::time::Instant;
use thrust_core::math::DVec3;
use thrust_core::world::Place;
use thrust_core::{Error, Result};
use thrust_scene::{Forest, Ground, Rough, TileDesc, TileHost, TileSpot, Tiles};
use thrust_text::Setter;

const RADIUS: f64 = 6.371e6;
const FRAMES: usize = 2000;
const ROUNDS: usize = 5;
const WORDS: usize = 200;

struct Plain;

impl TileHost for Plain {
    type Tile = ();
    type Kept = ();

    fn prepare(&mut self, _: TileSpot, _: &mut ()) -> Result<Option<()>> {
        Ok(Some(()))
    }

    fn show(&mut self, _: TileSpot, _: &mut (), _: bool) -> Result<()> {
        Ok(())
    }

    fn release(&mut self, _: TileSpot, _: ()) -> Result<()> {
        Ok(())
    }
}

fn report(name: &str, mut frame: impl FnMut(usize) -> Result<()>) -> Result<()> {
    let mut best = f64::MAX;
    for _ in 0..ROUNDS {
        let start = Instant::now();
        for index in 0..FRAMES {
            frame(index)?;
        }
        best = best.min(start.elapsed().as_secs_f64());
    }
    println!("{name}: {:.2} us a frame", best * 1.0e6 / FRAMES as f64);
    Ok(())
}

fn main() -> Result<()> {
    let relief = Rough::earth(RADIUS, 3);
    let up = DVec3::new(0.1, 1.0, 0.05).normalize();
    let eye = up * (RADIUS + thrust_scene::Relief::height(&relief, up, 1.0) + 2.0);
    let mut forest = Forest::new(Ground::new(0, Arc::new(relief)), RADIUS)?;
    forest.finish(eye, |_, _| Ok(()))?;
    report("ground of a planet", |_| forest.follow(eye, |_, _| Ok(())))?;

    let desc = TileDesc {
        side: 32,
        levels: 8,
        reach: 4.0,
        far: 8000.0,
        most: 2048,
        threads: 0,
        per_frame: 4096,
    };
    let mut tiles = Tiles::new(desc, |_| ())?;
    tiles.finish(Place::default(), &mut Plain)?;
    println!("{} tiles", tiles.count());
    report("tiles of an open world, moving", |index| {
        let away = DVec3::new(index as f64 * 2.0, 0.0, 0.0);
        tiles.follow(Place::default() + away, &mut Plain)
    })?;

    let mut setter = Setter::default();
    let font = thrust_platform::system_font().ok_or_else(|| Error::new("example.font", "no font"))?;
    setter.add_font(&font)?;
    let lines: Vec<_> = (0..WORDS)
        .map(|index| format!("Line {index} of a menu"))
        .collect();
    report("200 known lines of text", |_| {
        for line in &lines {
            black_box(setter.line(0, line)?);
        }
        Ok(())
    })
}
