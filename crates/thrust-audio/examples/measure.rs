use std::f32::consts::TAU;
use std::sync::Arc;
use std::time::Instant;
use thrust_audio::{Boxes, Clip, Frame, Limits, Material, Mixer, Opening, Sound, Source, Space, save_wav};
use thrust_core::math::{Quat, Vec3};
use thrust_core::{Error, Result};
use thrust_spatial::Aabb;

const RATE: f32 = 48000.0;
const FRAME: usize = 533;
const FRAMES: usize = 90 * 4;
const RUNS: usize = 7;

fn noise() -> Result<Arc<Clip>> {
    let mut noise = thrust_audio::Noise::new(3);
    let frames: Vec<Frame> = (0..48000).map(|_| [noise.sample() * 0.1; 2]).collect();
    let path = std::env::temp_dir().join(format!("thrust-measure-{}.wav", std::process::id()));
    save_wav(&path, &frames, 44100)?;
    let bytes = std::fs::read(&path).map_err(Error::wrap("measure.read", path.display()))?;
    std::fs::remove_file(&path).map_err(Error::wrap("measure.remove", path.display()))?;
    Ok(Arc::new(Clip::from_wav(&bytes)?))
}

fn house() -> Boxes {
    let boxes = (0..64).map(|index| {
        let place = Vec3::new(
            (index % 8) as f32 * 6.0 - 21.0,
            1.5,
            (index / 8) as f32 * 6.0 - 21.0,
        );
        let half = if index % 2 == 0 {
            Vec3::new(2.4, 1.5, 0.1)
        } else {
            Vec3::new(0.1, 1.5, 2.4)
        };
        (Aabb::around(place, half), Material::BRICK)
    });
    Boxes::new(boxes.collect())
}

fn measure(clip: &Arc<Clip>, walls: &Boxes, voices: usize, moving: bool) -> [f64; 2] {
    let limits = Limits {
        sounds: voices.max(1),
        voices: voices.max(1),
        rays: 48,
    };
    let (mut space, mut mixer) = Space::new(limits);
    let openings: Vec<_> = (0..8)
        .map(|index| Opening {
            position: Vec3::new(index as f32 * 5.0 - 18.0, 1.0, 3.0),
            open: 1.0,
        })
        .collect();
    space.set_openings(&openings);
    let ids: Vec<_> = (0..voices)
        .filter_map(|index| {
            let angle = index as f32 * 2.4;
            let distance = 1.0 + (index % 40) as f32 * 0.4;
            let sound = Sound {
                position: Vec3::new(angle.cos() * distance, 1.0, angle.sin() * distance),
                looped: true,
                ..Sound::default()
            };
            space.play(clip, sound)
        })
        .collect();
    let mut part = [[0.0; 2]; FRAME];
    let mut spent = [0.0; 2];
    for frame in 0..FRAMES {
        let time = frame as f32 * FRAME as f32 / RATE;
        if moving {
            space.listener.turn = Quat::from_rotation_y((time * 2.0).sin());
            space.listener.position.x = (time * 0.5 * TAU).sin();
            for id in &ids {
                if let Some(sound) = space.sound_mut(*id) {
                    sound.position.y = 1.0 + time.sin();
                }
            }
        }
        let start = Instant::now();
        space.update(FRAME as f32 / RATE, walls);
        let middle = Instant::now();
        mixer.fill(&mut part, RATE);
        if frame >= FRAMES / 4 {
            spent[0] += (middle - start).as_secs_f64();
            spent[1] += middle.elapsed().as_secs_f64();
        }
    }
    std::hint::black_box(&part);
    let frames = (FRAMES - FRAMES / 4) as f64;
    [
        spent[0] / frames * 1e6,
        spent[1] / (frames * FRAME as f64 / f64::from(RATE)) * 1e3,
    ]
}

fn main() -> Result<()> {
    let (clip, walls) = (noise()?, house());
    println!("voices  motion  mixer ms per second  update us per frame  mixer KiB  space KiB");
    for voices in [0, 32, 128, 256] {
        for moving in [false, true] {
            let mut runs = [(); RUNS].map(|()| measure(&clip, &walls, voices, moving));
            let [update, mixer] = [0, 1].map(|part| {
                runs.sort_unstable_by(|a, b| a[part].total_cmp(&b[part]));
                runs[RUNS / 2][part]
            });
            let limits = Limits {
                sounds: voices.max(1),
                voices: voices.max(1),
                rays: 48,
            };
            let own: Mixer = Space::new(limits).1;
            println!(
                "{voices:>6}  {moving:>6}  {mixer:>19.2}  {update:>19.1}  {:>9}  {:>9}",
                own.bytes() / 1024,
                Space::bytes(limits) / 1024,
            );
        }
    }
    Ok(())
}
