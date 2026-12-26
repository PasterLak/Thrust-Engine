use crate::{Planted, Road, Roads, Rule, TileDesc, TileHost, TileSpot, Tiles, rolling, turf};
use std::collections::HashMap;
use thrust_asset::decode_normal;
use thrust_core::Result;
use thrust_core::math::{DVec2, DVec3, Vec3, dvec2, dvec3};
use thrust_core::world::Place;

const SIDE: u32 = 32;

#[derive(Default)]
struct Shelf {
    shown: HashMap<TileSpot, bool>,
    busy: usize,
    most: usize,
}

impl TileHost for Shelf {
    type Tile = TileSpot;
    type Kept = TileSpot;

    fn prepare(&mut self, spot: TileSpot, tile: &mut TileSpot) -> Result<Option<TileSpot>> {
        assert_eq!(spot, *tile);
        self.busy += 1;
        if self.busy.is_multiple_of(3) {
            return Ok(None);
        }
        assert!(self.shown.insert(spot, false).is_none());
        self.most = self.most.max(self.shown.len());
        Ok(Some(spot))
    }

    fn show(&mut self, spot: TileSpot, _: &mut TileSpot, shown: bool) -> Result<()> {
        assert_eq!(self.shown.insert(spot, shown), Some(!shown));
        Ok(())
    }

    fn release(&mut self, spot: TileSpot, _: TileSpot) -> Result<()> {
        assert_eq!(self.shown.remove(&spot), Some(false));
        Ok(())
    }
}

impl Shelf {
    fn over(&self, at: DVec2) -> usize {
        let holds = |spot: &TileSpot| {
            let low = spot.corner(SIDE);
            at.cmpge(low).all() && at.cmplt(low + spot.side(SIDE)).all()
        };
        self.shown
            .iter()
            .filter(|(spot, shown)| **shown && holds(spot))
            .count()
    }
}

fn tiles(threads: usize) -> Result<Tiles<Shelf>> {
    let desc = TileDesc {
        side: SIDE,
        levels: 5,
        reach: 3.0,
        far: 1500.0,
        most: 512,
        threads,
        per_frame: 4,
    };
    Tiles::new(desc, |spot| spot)
}

#[test]
fn a_walk_never_shows_a_hole_or_two_tiles_at_once() -> Result<()> {
    for threads in [0, 2] {
        let mut shelf = Shelf::default();
        let mut tiles = tiles(threads)?;
        let start = dvec3(5e9, 0.0, -3e8);
        tiles.finish(Place::meters(start), &mut shelf)?;
        for frame in 0..3000 {
            let eye = start + dvec3(f64::from(frame) * 2.0, 0.0, f64::from(frame) * -0.7);
            tiles.follow(Place::meters(eye), &mut shelf)?;
            if frame % 100 == 0 {
                tiles.finish(Place::meters(eye), &mut shelf)?;
            }
            for index in 0..24 {
                let way = DVec2::from_angle(f64::from(index) * 2.4) * f64::from(index) * 50.0;
                let count = shelf.over(dvec2(eye.x, eye.z) + way);
                assert_eq!(count, 1, "{threads} threads, frame {frame}, {way}");
            }
            assert!(tiles.count() <= 512);
        }
        assert!(shelf.most < 512);
        let end = Place::meters(start + dvec3(6000.0, 0.0, -2100.0));
        tiles.finish(end, &mut shelf)?;
        let near = tiles.shown().map(|(spot, _)| spot.level).min();
        assert_eq!(near, Some(0));
        tiles.clear(&mut shelf)?;
        assert!(shelf.shown.is_empty());
    }
    Ok(())
}

#[test]
fn a_jump_far_away_settles_again() -> Result<()> {
    let mut shelf = Shelf::default();
    let mut tiles = tiles(3)?;
    for eye in [
        DVec3::ZERO,
        dvec3(1e6, 0.0, 0.0),
        dvec3(1e6, 0.0, 700.0),
        DVec3::ZERO,
    ] {
        for _ in 0..3 {
            tiles.follow(Place::meters(eye), &mut shelf)?;
        }
        tiles.finish(Place::meters(eye), &mut shelf)?;
        assert_eq!(shelf.over(dvec2(eye.x, eye.z)), 1);
    }
    Ok(())
}

fn hills(at: DVec2) -> f64 {
    rolling(3, at / 160.0) * 40.0 + rolling(4, at / 30.0) * 4.0
}

fn road(points: &[[f64; 2]]) -> Road {
    Road {
        points: points.iter().map(|at| DVec2::from_array(*at)).collect(),
        width: 6.0,
        shoulder: 5.0,
        smooth: 80.0,
    }
}

#[test]
fn a_road_lies_on_the_ground_that_it_shapes() -> Result<()> {
    let mut roads = Roads::default();
    let id = roads.add(
        &road(&[[0.0, 0.0], [150.0, 40.0], [300.0, -60.0], [500.0, 0.0]]),
        &hills,
    )?;
    let length = roads.length(id);
    assert!((520.0..640.0).contains(&length), "{length}");
    let mut last: Option<(DVec2, f32)> = None;
    for step in 0..length as u32 {
        let (at, height) = roads.walk(id, step as f32).unwrap();
        assert!((roads.press(at, hills(at), 0.0) - f64::from(height)).abs() < 1e-3);
        assert!(roads.away(at) < -2.9);
        if let Some((before, low)) = last {
            assert!((before.distance(at) - 1.0).abs() < 0.02);
            assert!((height - low).abs() < 0.25, "{}", height - low);
        }
        last = Some((at, height));
    }
    let far = dvec2(200.0, 400.0);
    assert_eq!((roads.press(far, 7.0, 1.0), roads.away(far)), (7.0, f32::MAX));
    let mut pieces = 0;
    for x in -1..9 {
        for z in -4..4 {
            let corner = dvec2(f64::from(x), f64::from(z)) * 64.0;
            let strip = roads.strip([corner, DVec2::splat(64.0)], 0.0);
            pieces += strip.indices.len() / 24;
            for vertex in &strip.vertices {
                assert!(decode_normal(vertex.normal)[1] > 0.9);
            }
            for corners in strip.indices.as_chunks::<3>().0 {
                let [a, b, c] = corners.map(|index| Vec3::from(strip.vertices[index as usize].position));
                assert!((b - a).cross(c - a).y > -1e-3);
            }
        }
    }
    assert_eq!(pieces, (length / 4.0).round() as usize);
    assert!(roads.add(&road(&[[0.0, 0.0]]), &hills).is_err());
    Ok(())
}

#[test]
fn a_side_road_meets_the_first_one_at_its_height() -> Result<()> {
    let mut roads = Roads::default();
    let main = roads.add(&road(&[[-300.0, 0.0], [300.0, 0.0]]), &hills)?;
    let side = roads.add(&road(&[[20.0, 0.0], [40.0, 200.0]]), &hills)?;
    let (_, own) = roads.walk(main, 320.0).unwrap();
    let (at, met) = roads.walk(side, 0.0).unwrap();
    assert!(
        (at.x - 20.0).abs() < 1e-6 && (own - met).abs() < 0.02,
        "{own} {met}"
    );
    Ok(())
}

#[test]
fn plants_follow_their_rules_and_do_not_depend_on_tiles() -> Result<()> {
    let mut roads = Roads::default();
    roads.add(&road(&[[0.0, 30.0], [128.0, 90.0]]), &hills)?;
    let rule = Rule {
        seed: 9,
        spacing: 3.0,
        share: 0.8,
        steepness: [0.0, 0.3],
        from_road: [2.0, f32::MAX],
        cover: 0.6,
        size: [0.7, 1.4],
        ..Rule::default()
    };
    let ground = |at: DVec2| roads.press(at, hills(at), 0.0);
    let grown = |corner: DVec2, side: f64| {
        let mut planted = Vec::new();
        rule.plant([corner, DVec2::splat(side)], &ground, &roads, &mut planted);
        let world = |plant: &Planted| {
            let at = corner + dvec2(f64::from(plant.at.x), f64::from(plant.at.z));
            [at.x, at.y].map(|side| (side * 100.0).round() as i64)
        };
        let mut places: Vec<_> = planted.iter().map(|plant| (world(plant), plant.pick)).collect();
        places.sort_unstable();
        for plant in planted {
            let at = corner + dvec2(f64::from(plant.at.x), f64::from(plant.at.z));
            assert!(roads.away(at) >= 1.99 && (0.7..=1.4).contains(&plant.size));
        }
        places
    };
    let whole = grown(DVec2::ZERO, 128.0);
    let mut parts: Vec<_> = (0..16)
        .flat_map(|index| grown(dvec2(f64::from(index % 4), f64::from(index / 4)) * 32.0, 32.0))
        .collect();
    parts.sort_unstable();
    assert!(whole.len() > 200, "{}", whole.len());
    assert_eq!(whole, parts);
    Ok(())
}

#[test]
fn neighbouring_ground_shares_its_edge() {
    let side = 64.0;
    let left = turf(dvec2(1e7, 0.0), side, 16, 2.0, &hills);
    let right = turf(dvec2(1e7 + side, 0.0), side, 16, 2.0, &hills);
    for row in 1..18 {
        let [a, b] = [&left.vertices[row * 19 + 17], &right.vertices[row * 19 + 1]];
        assert!(a.position[1] == b.position[1] && a.normal == b.normal);
        assert!(a.position[0] == 64.0 && b.position[0] == 0.0);
    }
    for corners in left.indices.as_chunks::<3>().0 {
        let [a, b, c] = corners.map(|index| Vec3::from(left.vertices[index as usize].position));
        assert!((b - a).cross(c - a).y > -1e-3);
    }
}
