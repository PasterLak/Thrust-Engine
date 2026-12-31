use super::*;
use std::time::Instant;

fn windy(wind: f32) -> Swell {
    Swell::new(SwellDesc {
        wind,
        heading: vec2(0.8, 0.6),
        strength: 1.0,
    })
}

fn summed(desc: &SwellDesc, place: Vec2, time: f32) -> Vec3 {
    let mut total = Vec3::ZERO;
    for index in 0..DRAWN_SIDE * DRAWN_SIDE {
        let cell = [index % DRAWN_SIDE, index / DRAWN_SIDE];
        let Source {
            with,
            against,
            along,
            pace,
        } = source(desc, cell);
        let spin = Vec2::from_angle(-pace * time);
        let height = times(with, spin) + times(against, vec2(spin.x, -spin.y));
        let seen = times(height, Vec2::from_angle(number(cell).dot(place)));
        total += vec3(seen.y * along.x * CHOP, seen.x, seen.y * along.y * CHOP);
    }
    total
}

#[test]
fn sheets_hold_every_wave_of_the_drawn_spectrum() {
    for wind in [0.2, 0.6, 1.0] {
        let mut swell = windy(wind);
        swell.go(7.3);
        for [x, y] in [[0, 0], [5, 90], [77, 31]] {
            let place = vec2(x as f32, y as f32) * (TILE / SIDE as f32);
            let time = (swell.key as f64 * BETWEEN) as f32;
            let (sheet, sum) = (swell.sheets[0][y * SIDE + x], summed(&swell.desc, place, time));
            assert!(sheet.distance(sum) < 1e-3, "{sheet} is not {sum}");
        }
    }
}

#[test]
fn heights_between_cells_and_moments_are_near() {
    for wind in [0.2, 0.6, 1.0] {
        let mut swell = windy(wind);
        let (mut wrong, mut whole) = (0.0f32, 0.0f32);
        for index in 0..60 {
            let time = 3.0 + index as f32 * 0.137;
            swell.go(f64::from(time));
            let still = vec2(index as f32 * 5.31, index as f32 * 3.77);
            let sum = summed(&swell.desc, still, time);
            let seen = swell.at(still + vec2(sum.x, sum.z)).height;
            wrong += (seen - sum.y).powi(2);
            whole += sum.y.powi(2);
        }
        let (wrong, whole) = ((wrong / 60.0).sqrt(), (whole / 60.0).sqrt());
        println!(
            "wind {wind}: waves {:.1} cm, error {:.2} cm",
            whole * 100.0,
            wrong * 100.0
        );
        assert!(wrong < whole * 0.05 + 0.004, "{wrong} of {whole}");
    }
}

#[test]
fn time_alone_decides_the_waves() {
    let mut steady = windy(0.7);
    for step in 0..=600 {
        steady.go(f64::from(step) / 120.0);
    }
    let mut jumped = windy(0.7);
    jumped.go(400.0);
    jumped.go(5.0);
    let mut moved = jumped.clone();
    moved.shift(vec2(1000.0, -370.0));
    for index in 0..50 {
        let place = vec2(index as f32 * 7.7 - 100.0, index as f32 * -3.1);
        assert_eq!(steady.at(place), jumped.at(place));
        let near = moved.at(place - vec2(1000.0, -370.0)).height;
        assert!((near - jumped.at(place).height).abs() < 1e-3);
    }
}

#[test]
#[ignore = "a measurement"]
fn cost_of_swell() {
    let mut swell = windy(0.6);
    let start = Instant::now();
    for step in 1..=200 {
        swell.go(f64::from(step) * BETWEEN);
    }
    let sheet = start.elapsed().as_secs_f64() / 200.0;
    let start = Instant::now();
    let mut sum = 0.0;
    for index in 0..100_000 {
        sum += swell.at(vec2(index as f32 * 0.37, index as f32 * 0.11)).height;
    }
    let point = start.elapsed().as_secs_f64() / 100_000.0;
    println!(
        "a sheet {:.0} us, a point {:.0} ns, {sum}",
        sheet * 1e6,
        point * 1e9
    );
}
