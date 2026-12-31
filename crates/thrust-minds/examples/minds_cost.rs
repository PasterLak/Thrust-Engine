use std::hint::black_box;
use std::time::Instant;
use thrust_core::{Error, Result};
use thrust_minds::{Ask, Host, State, Status, UNRESOLVED, read};

const GUARDS: usize = 10_000;
const FRAMES: usize = 300;
const NAMES: [&str; 5] = ["health", "distance", "hidden", "food", "tired"];
const TEXT: &str = "mind guard {
    when health < 20 until health > 80 { flee }
    when distance < 10 and not hidden { chase hit }
    choose { want 100 - food { eat } want tired * 2 { sleep } want 5 { walk wait 1 walk } }
}";

struct Guard {
    values: [f32; 5],
    acts: u64,
}

impl Host for Guard {
    fn value(&mut self, ask: &Ask) -> Result<f32> {
        let value = self.values.get(ask.id as usize).copied();
        value.ok_or_else(|| Error::new("minds.example", ask.text.clone()))
    }

    fn act(&mut self, _: &Ask, _: bool) -> Result<Status> {
        self.acts += 1;
        Ok(if self.acts.is_multiple_of(97) {
            Status::Done
        } else {
            Status::Busy
        })
    }
}

fn main() -> Result<()> {
    let mut minds = read(TEXT)?;
    minds[0].resolve(|ask| {
        let place = NAMES.iter().position(|name| *name == ask.name);
        place.map_or(UNRESOLVED, |place| place as u32)
    });
    let mut states = vec![State::default(); GUARDS];
    let mut guard = Guard {
        values: [0.0; 5],
        acts: 0,
    };
    let mut times = Vec::with_capacity(FRAMES);
    for frame in 0..FRAMES {
        let start = Instant::now();
        for (index, state) in states.iter_mut().enumerate() {
            let wave = |rate: usize| ((frame * rate + index * 31) % 100) as f32;
            guard.values = [wave(3), wave(1), 0.0, wave(2), wave(1) * 0.5];
            minds[0].step(state, 1.0 / 60.0, &mut guard)?;
        }
        times.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    black_box(&states);
    times.sort_unstable_by(f64::total_cmp);
    let bytes = size_of::<State>();
    println!(
        "{GUARDS} guards: median {:.3} ms a step, {bytes} bytes each",
        times[FRAMES / 2]
    );
    Ok(())
}
