use super::*;
use std::f32::consts::{PI, TAU};
use thrust_asset::{Fur, Influence, Mesh, Vertex, encode_normal};
use thrust_core::Result;
use thrust_core::math::vec3;

const RADIUS: f32 = 0.1;
const FRAME: f32 = 1.0 / 60.0;

struct Head {
    mesh: Mesh,
    influences: Vec<Influence>,
    hair: Hair,
}

fn ball() -> Mesh {
    let (rows, columns) = (16u32, 32u32);
    let mut mesh = Mesh::default();
    for corner in 0..(rows + 1) * (columns + 1) {
        let down = (corner / (columns + 1)) as f32 / rows as f32 * PI;
        let turn = (corner % (columns + 1)) as f32 / columns as f32 * TAU;
        let normal = vec3(down.sin() * turn.cos(), down.cos(), down.sin() * turn.sin());
        mesh.vertices.push(Vertex {
            position: (normal * RADIUS).to_array(),
            normal: encode_normal(normal.to_array()),
            uv: [0.5; 2],
        });
    }
    for corner in (0..rows).flat_map(|row| (0..columns).map(move |column| row * (columns + 1) + column)) {
        let below = corner + columns + 1;
        mesh.indices
            .extend([corner, corner + 1, below, below, corner + 1, below + 1]);
    }
    mesh
}

fn head(count: usize) -> Result<Head> {
    let fur = Fur {
        density: 20_000.0,
        length: [0.16, 0.2],
        joints: 9,
        comb: [0.0, -1.1, 0.0],
        ..Fur::default()
    };
    let mesh = fur.grow(&ball(), |place| (place.y / RADIUS + 0.6).clamp(0.0, 1.0));
    let locks = Locks::choose(&mesh, &fur, count, 9)?;
    let influences = locks.bind(&mesh, &fur)?;
    Ok(Head {
        mesh,
        influences,
        hair: Hair::new(HairDesc::default(), locks),
    })
}

fn skull(place: &Affine3A) -> [Capsule; 1] {
    [Capsule {
        ends: [place.translation.into(); 2],
        radius: RADIUS,
    }]
}

impl Head {
    fn sway(&mut self, place: Affine3A) {
        self.hair.sway(&place, &skull(&place), Vec3::ZERO, FRAME);
    }

    fn drawn(&self) -> Vec<Vec3> {
        let mut bones = vec![Affine3A::IDENTITY; self.hair.locks.bones()];
        self.hair.write(&mut bones);
        let pairs = self.mesh.vertices.iter().zip(&self.influences);
        let bent = pairs.map(|(vertex, influence)| {
            let held = influence.binds.iter().zip(influence.weights);
            let moved = held.map(|(bone, weight)| {
                bones[*bone as usize].transform_point3(vertex.position.into()) * f32::from(weight)
            });
            moved.sum::<Vec3>() / 65535.0
        });
        bent.collect()
    }

    fn sunk(&self) -> f32 {
        let drawn = self.drawn();
        let inside = drawn.iter().filter(|place| place.length() < RADIUS - 0.002);
        inside.count() as f32 / drawn.len() as f32
    }
}

fn nodding(time: f32) -> Affine3A {
    let turn =
        Quat::from_rotation_y((time * 5.0).sin() * 1.1) * Quat::from_rotation_x((time * 3.0).sin() * 0.6);
    Affine3A::from_rotation_translation(turn, vec3(3.0, 1.7, -2.0))
}

#[test]
fn hair_swings_with_the_head_and_stays_out_of_it() -> Result<()> {
    let mut head = head(64)?;
    head.sway(nodding(0.0));
    let rest = head.drawn();
    let (mut farthest, mut deepest) = (0.0_f32, 0.0_f32);
    for frame in 1..240 {
        head.sway(nodding(frame as f32 * FRAME));
        let drawn = head.drawn();
        for ((now, before), vertex) in drawn.iter().zip(&rest).zip(&head.mesh.vertices) {
            if vertex.uv[0] == 0.0 {
                assert!(now.distance(*before) < 1e-4);
            }
            farthest = farthest.max(now.distance(*before));
        }
        deepest = deepest.max(head.sunk());
    }
    println!("moved {farthest} m, {:.2} % inside", deepest * 100.0);
    assert!(farthest > 0.05 && farthest < 0.7, "{farthest}");
    assert!(deepest < 0.01, "{deepest}");
    Ok(())
}

#[test]
fn hair_keeps_its_length_and_hangs_from_a_turned_head() -> Result<()> {
    let mut head = head(48)?;
    head.sway(Affine3A::IDENTITY);
    let low = |head: &Head, down: Vec3| {
        head.hair
            .places()
            .map(|place| place.dot(down))
            .fold(0.0, f32::max)
    };
    assert!(low(&head, Vec3::Y) < 0.3);
    let upside = Affine3A::from_rotation_x(PI);
    head.sway(upside);
    for _ in 0..300 {
        head.sway(upside);
    }
    let tips: Vec<Vec3> = head.hair.places().skip(8).step_by(9).collect();
    let hanging = tips.iter().filter(|tip| tip.y < -0.08).count();
    println!("{hanging} of {} tips hang", tips.len());
    assert!(hanging * 10 > tips.len() * 6);
    let places: Vec<Vec3> = head.hair.places().collect();
    for (now, rest) in places
        .as_chunks::<9>()
        .0
        .iter()
        .zip(head.hair.locks.lines.as_chunks::<9>().0)
    {
        for (now, rest) in now.windows(2).zip(rest.windows(2)) {
            let [now, rest] = [now, rest].map(|pair| pair[0].distance(pair[1]));
            assert!((now - rest).abs() < rest * 0.1, "{now} {rest}");
        }
    }
    assert!(head.hair.is_still());
    Ok(())
}

#[test]
fn styled_hair_hangs_down_and_rests_as_it_fell() -> Result<()> {
    let mut head = head(64)?;
    let before: f32 = head.mesh.vertices.iter().map(|vertex| vertex.position[1]).sum();
    let place = Affine3A::IDENTITY;
    let influences = head.influences.clone();
    head.hair.style(4.0, &skull(&place), &mut head.mesh, &influences);
    let after: f32 = head.mesh.vertices.iter().map(|vertex| vertex.position[1]).sum();
    assert!((before - after) / head.mesh.vertices.len() as f32 > 0.03);
    for _ in 0..60 {
        head.sway(place);
    }
    for (place, vertex) in head.drawn().iter().zip(&head.mesh.vertices) {
        assert!(place.distance(vertex.position.into()) < 2e-3);
    }
    assert!(head.hair.is_still() && head.sunk() < 0.01, "{}", head.sunk());
    Ok(())
}

#[test]
fn a_resting_coat_is_not_changed_and_a_jump_starts_anew() -> Result<()> {
    let mut head = head(24)?;
    for _ in 0..60 {
        head.sway(Affine3A::IDENTITY);
    }
    assert!(head.hair.is_still());
    for (place, vertex) in head.drawn().iter().zip(&head.mesh.vertices) {
        assert!(place.distance(vertex.position.into()) < 1e-4);
    }
    let far = Affine3A::from_translation(vec3(50.0, 0.0, 0.0));
    head.sway(far);
    head.sway(far);
    for (place, rest) in head.hair.places().zip(&head.hair.locks.lines) {
        assert!(place.distance(far.transform_point3(*rest)) < 1e-3);
    }
    Ok(())
}

#[test]
fn wind_carries_hair_at_any_frame_rate() -> Result<()> {
    let ends = [30, 60, 144].map(|rate| -> Result<f32> {
        let mut head = head(24)?;
        let place = Affine3A::IDENTITY;
        let mut sum = 0.0;
        for _ in 0..rate * 6 {
            let wind = vec3(8.0, 0.0, 0.0);
            head.hair.sway(&place, &skull(&place), wind, 1.0 / rate as f32);
            sum += head.hair.places().map(|place| place.x).sum::<f32>();
        }
        Ok(sum / (rate as f32 * 6.0 * 24.0 * 9.0))
    });
    let [slow, usual, fast] = ends;
    let (slow, usual, fast) = (slow?, usual?, fast?);
    println!("{slow} {usual} {fast}");
    assert!(usual > 0.01 && (slow - usual).abs() < 0.004 && (fast - usual).abs() < 0.004);
    Ok(())
}

#[test]
#[ignore = "measures"]
fn cost() -> Result<()> {
    let mut head = head(128)?;
    head.sway(nodding(0.0));
    let start = std::time::Instant::now();
    for frame in 0..600 {
        head.sway(nodding(frame as f32 * FRAME));
    }
    let spent = start.elapsed().as_secs_f32() * 1e6 / 600.0;
    println!(
        "{spent:.0} µs per frame for {} locks of 9 points",
        head.hair.locks.count()
    );
    Ok(())
}
