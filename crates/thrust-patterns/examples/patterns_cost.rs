use std::time::Instant;
use thrust_core::Result;
use thrust_patterns::{Limits, Options, Pattern, Sheet};

const SAMPLE: [&str; 11] = [
    "################",
    "#....#.........#",
    "#....#.........#",
    "#....+....######",
    "#....#....#....#",
    "######....+....#",
    "#....#....#....#",
    "#....+....#....#",
    "#....#....######",
    "#....#.........#",
    "################",
];

fn main() -> Result<()> {
    let cells: Vec<u16> = SAMPLE.concat().bytes().map(u16::from).collect();
    let sample = Sheet {
        width: 16,
        height: 11,
        cells: &cells,
    };
    for side in [2, 3] {
        let options = Options {
            side,
            ..Options::default()
        };
        let pattern = Pattern::learn(&[sample], options, Limits::default())?;
        for size in [32, 64, 128, 256] {
            let (mut times, mut missed) = (Vec::new(), 0);
            for seed in 0..15 {
                let start = Instant::now();
                let grown = pattern.grow(size, size, seed, &[]);
                times.push(start.elapsed().as_secs_f64() * 1000.0);
                missed += usize::from(grown.is_err());
            }
            times.sort_unstable_by(f64::total_cmp);
            let kinds = pattern.kinds();
            println!(
                "side {side}, {kinds} kinds, {size} x {size}: median {:.2} ms, worst {:.2} ms, {missed} of 15 not found",
                times[7], times[14]
            );
        }
    }
    let options = Options {
        side: 3,
        ..Options::default()
    };
    let pattern = Pattern::learn(&[sample], options, Limits::default())?;
    for row in pattern.grow(60, 18, 7, &[])?.chunks(60) {
        println!(
            "{}",
            row.iter().map(|cell| char::from(*cell as u8)).collect::<String>()
        );
    }
    Ok(())
}
