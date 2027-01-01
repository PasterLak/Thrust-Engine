use super::{RigidBodies, vector};
use rapier3d::parry::utils::Array2;
use rapier3d::prelude::{ColliderBuilder, ColliderHandle};
use thrust_core::math::{DVec3, I64Vec3, Vec3, vec3};
use thrust_core::world::{CELL, Origin, Place};

const PER_CELL: i64 = 32;
const CORNERS: usize = 33;
const REACH: f32 = 12.0;
const MOST_TILES: usize = 64;

#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
struct Tile {
    key: [i64; 2],
    collider: ColliderHandle,
    seen: u64,
}

#[derive(Default)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub struct GroundTiles {
    tiles: Vec<Tile>,
    frame: u64,
}

fn side() -> f32 {
    CELL as f32 / PER_CELL as f32
}

fn corner(key: [i64; 2], height: i64) -> Place {
    let [x, z] = key;
    let cell = I64Vec3::new(x.div_euclid(PER_CELL), height, z.div_euclid(PER_CELL));
    let part = [x, z].map(|value| value.rem_euclid(PER_CELL) as f64 * f64::from(side()));
    Place::new(cell, DVec3::new(part[0], 0.0, part[1]))
}

fn key(place: Place) -> [i64; 2] {
    let (cell, offset) = (place.cell(), place.offset());
    [(cell.x, offset.x), (cell.z, offset.z)]
        .map(|(cell, offset)| cell * PER_CELL + (offset / side()).floor() as i64)
}

impl GroundTiles {
    pub fn count(&self) -> usize {
        self.tiles.len()
    }
}

impl RigidBodies {
    pub fn follow_ground(
        &mut self,
        ground: &mut GroundTiles,
        origin: Origin,
        around: &[Vec3],
        mut above: impl FnMut(Place) -> f64,
    ) {
        ground.frame += 1;
        for center in around {
            let low = key(origin.place(*center - vec3(REACH, 0.0, REACH)));
            let high = key(origin.place(*center + vec3(REACH, 0.0, REACH)));
            for x in low[0]..=high[0] {
                for z in low[1]..=high[1] {
                    let known = ground.tiles.iter_mut().find(|tile| tile.key == [x, z]);
                    if let Some(tile) = known {
                        tile.seen = ground.frame;
                        continue;
                    }
                    if ground.tiles.len() == MOST_TILES && !self.forget_tile(ground) {
                        return;
                    }
                    let height = origin.place(*center).cell().y;
                    let collider = self.add_tile(origin, corner([x, z], height), &mut above);
                    ground.tiles.push(Tile {
                        key: [x, z],
                        collider,
                        seen: ground.frame,
                    });
                }
            }
        }
    }

    fn forget_tile(&mut self, ground: &mut GroundTiles) -> bool {
        let old = ground.tiles.iter().enumerate();
        let old = old.filter(|(_, tile)| tile.seen < ground.frame);
        let Some(index) = old.min_by_key(|(_, tile)| tile.seen).map(|(index, _)| index) else {
            return false;
        };
        let tile = ground.tiles.swap_remove(index);
        let world = &mut self.world;
        world.colliders.remove(
            tile.collider,
            &mut world.islands,
            &mut world.bodies,
            &mut world.soft_bodies,
            true,
        );
        self.changed = true;
        true
    }

    fn add_tile(
        &mut self,
        origin: Origin,
        corner: Place,
        above: &mut impl FnMut(Place) -> f64,
    ) -> ColliderHandle {
        let spacing = side() / (CORNERS - 1) as f32;
        let mut heights = Vec::with_capacity(CORNERS * CORNERS);
        for x in 0..CORNERS {
            for z in 0..CORNERS {
                heights.push(above(corner + vec3(x as f32, 0.0, z as f32) * spacing) as f32);
            }
        }
        let base = heights[CORNERS * CORNERS / 2];
        heights.iter_mut().for_each(|height| *height -= base);
        let middle = origin.local(corner) + vec3(side() * 0.5, base, side() * 0.5);
        let field = ColliderBuilder::heightfield(
            Array2::new(CORNERS, CORNERS, heights),
            vector(vec3(side(), 1.0, side())),
        );
        self.changed = true;
        self.world
            .colliders
            .insert(field.translation(vector(middle)).friction(0.9))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rigid::{BodyDesc, Shape};
    use thrust_core::math::Quat;

    #[test]
    fn a_ball_rolls_over_tiles_far_from_the_centre() {
        let far = Place::meters(DVec3::new(4.5e12, 3.0e9, -7.0e11));
        let above = |place: Place| {
            let way = place - far;
            (way.x * 0.05).sin() * 2.0 - way.x * 0.15 - way.y
        };
        let mut origin = Origin::near(far);
        let mut bodies = RigidBodies::new(0.3, 1.7);
        let mut ground = GroundTiles::default();
        let start = origin.local(far);
        let ball = bodies.add(
            &Shape::ball(Vec3::ZERO, 0.4),
            BodyDesc {
                rotation: Quat::IDENTITY,
                position: start + Vec3::Y,
                mass: 5.0,
                friction: 0.6,
                bounce: 0.0,
                drag: 0.02,
                buoyancy: 1.0,
            },
        );
        bodies.release(ball, Vec3::X, Vec3::ZERO);
        let mut place = start + Vec3::Y;
        for _ in 0..60 * 40 {
            if let Some(shift) = origin.follow(place) {
                bodies.shift(shift);
                place -= shift.meters();
            }
            bodies.follow_ground(&mut ground, origin, &[place], above);
            bodies.advance(1.0 / 60.0, None, |_, now| place = now.translation.into());
            let high = -above(origin.place(place));
            assert!((0.2..2.5).contains(&high), "{high} above the ground");
        }
        let travelled = (origin.place(place) - far).x;
        assert!(travelled > 100.0, "{travelled}");
        assert!(ground.count() <= MOST_TILES);
    }

    #[test]
    fn things_fall_slower_on_a_moon_and_float_on_water_all_the_same() {
        let fallen = |pull: f32, water: Option<f32>| {
            let mut bodies = RigidBodies::new(0.3, 1.7);
            bodies.surround(crate::Surroundings {
                water,
                ..Default::default()
            });
            let desc = BodyDesc {
                rotation: Quat::IDENTITY,
                position: Vec3::ZERO,
                mass: 5.0,
                friction: 0.6,
                bounce: 0.0,
                drag: 0.0,
                buoyancy: 2.0,
            };
            let ball = bodies.add(&Shape::ball(Vec3::ZERO, 0.4), desc);
            bodies.set_pull(Vec3::Y * -pull);
            bodies.release(ball, Vec3::ZERO, Vec3::ZERO);
            let frames = if water.is_some() { 900 } else { 60 };
            (0..frames).for_each(|_| bodies.advance(1.0 / 60.0, None, |_, _| {}));
            bodies.place(ball).translation.y
        };
        assert!((fallen(1.62, None) + 0.81).abs() < 0.03);
        assert!((fallen(9.81, None) + 4.905).abs() < 0.12);
        assert!((fallen(1.62, Some(0.0)) - fallen(9.81, Some(0.0))).abs() < 0.05);
    }
}
