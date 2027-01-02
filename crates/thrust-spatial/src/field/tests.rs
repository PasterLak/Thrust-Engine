use super::*;
use thrust_core::Random;
use thrust_core::math::vec3;

type Mesh = (Vec<Vec3>, Vec<[u32; 3]>);

fn cup(around: u32) -> Mesh {
    let outline = [
        [0.0, 0.0],
        [0.3, 0.0],
        [0.4, 0.8],
        [0.36, 0.8],
        [0.27, 0.05],
        [0.0, 0.05],
    ];
    let mut points = Vec::new();
    for step in 0..around {
        let turn = step as f32 / around as f32 * std::f32::consts::TAU;
        points.extend(outline.map(|[r, y]: [f32; 2]| vec3(r * turn.cos(), y, r * turn.sin())));
    }
    let rows = outline.len() as u32;
    let mut triangles = Vec::new();
    for step in 0..around {
        for row in 0..rows - 1 {
            let [a, b] = [step, (step + 1) % around].map(|step| step * rows + row);
            triangles.extend([[a, a + 1, b + 1], [a, b + 1, b]]);
        }
    }
    (points, triangles)
}

fn brute(triangles: &[triangle::Triangle], place: Vec3) -> f32 {
    let nearest = triangles.iter().map(|triangle| triangle.distance(place));
    let (squared, _) = nearest.min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
    squared.sqrt()
}

fn within(place: Vec3) -> bool {
    let round = vec3(place.x, 0.0, place.z).length();
    let outer = 0.3 + 0.125 * place.y;
    let inner = 0.27 + (place.y - 0.05) * 0.12;
    (0.0..0.8).contains(&place.y) && round < outer && (place.y < 0.05 || round > inner)
}

#[test]
fn distances_and_sides_match_brute_force() {
    let (points, triangles) = cup(256);
    let desc = FieldDesc {
        spacing: 0.01,
        band: 0.05,
        ..FieldDesc::default()
    };
    let field = DistanceField::new(&points, &triangles, &desc).unwrap();
    let all = triangle::read(&points, &triangles);
    let mut random = Random::new(5);
    let (mut near, mut worst) = (0, 0.0f32);
    for _ in 0..20_000 {
        let place = vec3(
            random.range(-0.6, 0.6),
            random.range(-0.2, 1.0),
            random.range(-0.6, 0.6),
        );
        let away = brute(&all, place);
        let seen = field.at(place);
        if away > 0.002 {
            assert_eq!(field.is_inside(place), within(place), "{place} {seen:?}");
        }
        if away < 0.04 {
            let seen = seen.unwrap();
            worst = worst.max((seen.distance.abs() - away).abs());
            near += 1;
        } else if away > 0.07 {
            assert_eq!(seen, None, "{place}");
        }
    }
    println!(
        "{near} places near, wrong by {:.2} mm at most, {} KB",
        worst * 1e3,
        field.bytes() / 1024
    );
    assert!(near > 1000 && worst < 0.005, "{near} {worst}");
}

#[test]
fn leaving_out_far_triangles_changes_no_sample() {
    let (mut points, triangles) = cup(60);
    let mut random = Random::new(9);
    for point in &mut points {
        *point += vec3(random.unit(), random.unit(), random.unit()) * 0.02;
    }
    for shift in [0.0, 7.0, 300.0, 3000.0] {
        let points: Vec<_> = points.iter().map(|point| *point + Vec3::splat(shift)).collect();
        let field = DistanceField::new(&points, &triangles, &FieldDesc::default()).unwrap();
        let mut all = triangle::read(&points, &triangles);
        all.iter_mut().for_each(|triangle| triangle.shift(-field.corner));
        for (brick, state) in grid(field.size).zip(&field.bricks) {
            if *state >= INSIDE || brick.x % 2 == 1 {
                continue;
            }
            let low = brick.as_vec3() * (field.spacing * CELLS as f32);
            for cell in grid(UVec3::splat(POINTS)) {
                let place = low + cell.as_vec3() * field.spacing;
                let (mut least, mut side) = (f32::MAX, 0.0);
                for (squared, facing) in all.iter().map(|triangle| triangle.distance(place)) {
                    if squared < least {
                        (least, side) = (squared, facing);
                    }
                }
                let share = (least.sqrt() / field.band).min(1.0) * WHOLE;
                let sample = field.samples[*state as usize * SAMPLES + sample_of(cell)];
                assert_eq!(sample, share.copysign(side) as i16, "{place}");
            }
        }
    }
}

#[test]
fn normals_lead_out_of_the_mesh() {
    let (points, triangles) = cup(128);
    let field = DistanceField::new(&points, &triangles, &FieldDesc::default()).unwrap();
    let inner = field.at(vec3(0.0, 0.09, 0.0)).unwrap();
    assert!(
        inner.normal.y > 0.95 && (inner.distance - 0.04).abs() < 0.003,
        "{inner:?}"
    );
    let outer = field.at(vec3(0.38, 0.4, 0.0)).unwrap();
    assert!(outer.normal.x > 0.95, "{outer:?}");
}

#[test]
fn what_cannot_be_made_is_refused() {
    let (points, triangles) = cup(16);
    let small = FieldDesc {
        most_bytes: 1000,
        ..FieldDesc::default()
    };
    assert!(DistanceField::new(&points, &triangles, &small).is_err());
    assert!(DistanceField::new(&points, &[], &FieldDesc::default()).is_err());
    assert!(DistanceField::new(&points, &[[0, 1, 9999]], &FieldDesc::default()).is_err());
    assert!(DistanceField::new(&[Vec3::NAN; 3], &[[0, 1, 2]], &FieldDesc::default()).is_err());
}

#[test]
#[ignore = "benchmark"]
fn bench_a_field() {
    let (points, triangles) = cup(100);
    let build = || DistanceField::new(&points, &triangles, &FieldDesc::default()).unwrap();
    thrust_counting::bench_fresh("spatial/build a field", || (), |()| drop(build()));
    let field = build();
    let mut random = Random::new(5);
    let places: Vec<_> = (0..1000)
        .map(|_| {
            vec3(
                random.range(-0.4, 0.4),
                random.range(0.0, 0.8),
                random.range(-0.4, 0.4),
            )
        })
        .collect();
    thrust_counting::bench("spatial/1000 places in a field", || {
        std::hint::black_box(places.iter().filter(|place| field.at(**place).is_some()).count());
    });
}
