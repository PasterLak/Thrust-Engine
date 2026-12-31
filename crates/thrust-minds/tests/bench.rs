#![allow(clippy::unwrap_used)]

use thrust_core::{Error, Result};
use thrust_minds::{Ask, Host, State, Status, UNRESOLVED, read};

const GUARDS: usize = 10_000;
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

#[test]
#[ignore = "benchmark"]
fn bench_minds() {
    let mut minds = read(TEXT).unwrap();
    minds[0].resolve(|ask| {
        let place = NAMES.iter().position(|name| *name == ask.name);
        place.map_or(UNRESOLVED, |place| place as u32)
    });
    let mut states = vec![State::default(); GUARDS];
    let (values, mut frame) = ([0.0; 5], 0);
    let mut guard = Guard { values, acts: 0 };
    thrust_counting::bench("minds/10000 guards decide", || {
        frame += 1;
        for (index, state) in states.iter_mut().enumerate() {
            let wave = |rate: usize| ((frame * rate + index * 31) % 100) as f32;
            guard.values = [wave(3), wave(1), 0.0, wave(2), wave(1) * 0.5];
            minds[0].step(state, 1.0 / 60.0, &mut guard).unwrap();
        }
    });
}
