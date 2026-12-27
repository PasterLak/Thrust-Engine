use super::RigidBodies;
use rapier3d::prelude::PhysicsWorld;
use std::sync::Arc;
use thrust_core::{Error, Result};

#[cfg(feature = "cores")]
type Pool = rayon::ThreadPool;
#[cfg(not(feature = "cores"))]
type Pool = ();

#[derive(Clone, Default)]
pub(super) struct Crew(Option<Arc<Pool>>);

#[cfg(feature = "cores")]
fn pool(count: usize) -> Result<Pool> {
    let builder = rayon::ThreadPoolBuilder::new().num_threads(count);
    let named = builder.thread_name(|index| format!("physics {index}"));
    named
        .build()
        .map_err(|error| Error::new("physics.cores", error.to_string()))
}

#[cfg(not(feature = "cores"))]
fn pool(_: usize) -> Result<Pool> {
    let text = "several cores need the feature `cores` of thrust-physics";
    Err(Error::new("physics.cores", text))
}

#[cfg(feature = "cores")]
pub(super) fn step(world: &mut PhysicsWorld, crew: &Crew) {
    static ALONE: std::sync::OnceLock<Option<Pool>> = std::sync::OnceLock::new();
    let alone = || ALONE.get_or_init(|| pool(1).ok()).as_ref();
    match crew.0.as_deref().or_else(alone) {
        Some(pool) => pool.install(|| world.step()),
        None => world.step(),
    }
}

#[cfg(not(feature = "cores"))]
pub(super) fn step(world: &mut PhysicsWorld, crew: &Crew) {
    debug_assert!(crew.0.is_none());
    world.step();
}

impl Crew {
    #[cfg(feature = "cores")]
    pub fn each<T: Send>(&self, tasks: &mut [T], run: impl Fn(&mut T) + Sync) {
        use rayon::prelude::*;
        match &self.0 {
            Some(pool) if tasks.len() > 1 => pool.install(|| {
                tasks.par_iter_mut().with_max_len(1).for_each(&run);
            }),
            _ => tasks.iter_mut().for_each(run),
        }
    }

    #[cfg(not(feature = "cores"))]
    pub fn each<T: Send>(&self, tasks: &mut [T], run: impl Fn(&mut T) + Sync) {
        tasks.iter_mut().for_each(run);
    }
}

impl RigidBodies {
    pub fn use_cores(&mut self, count: usize) -> Result<()> {
        self.crew = Crew(if count > 1 {
            Some(Arc::new(pool(count)?))
        } else {
            None
        });
        Ok(())
    }
}

#[cfg(all(test, feature = "cores"))]
mod tests {
    use crate::{BodyDesc, RigidBodies, Shape};
    use std::time::Instant;
    use thrust_core::math::{Affine3A, Quat, Vec3, vec3};
    use thrust_core::{Error, Result};

    const FRAME: f32 = 1.0 / 60.0;

    fn piles(count: usize, cores: usize) -> Result<RigidBodies> {
        let mut bodies = RigidBodies::new(0.2, 1.7);
        bodies.use_cores(cores)?;
        bodies.add_wall(vec3(0.0, -0.5, 0.0), vec3(200.0, 0.5, 200.0), 0.0);
        let corner = |bits: usize| {
            let side = |bit: usize| if bits >> bit & 1 == 0 { -0.5 } else { 0.5 };
            vec3(side(0), side(1), side(2))
        };
        let shape = Shape::hull((0..8).map(corner)).ok_or_else(|| Error::new("test.shape", "no hull"))?;
        let side = (count as f32 / 10.0).sqrt().ceil() as usize;
        for index in 0..count {
            let (pile, level) = (index / 10, index % 10);
            let shift = (index * 7919 % 100) as f32 * 0.0008;
            let place = vec3((pile % side) as f32, level as f32, (pile / side) as f32);
            let body = bodies.add(
                &shape,
                BodyDesc {
                    rotation: Quat::IDENTITY,
                    position: place * vec3(1.3, 1.05, 1.3) + vec3(shift, 0.55, -shift),
                    mass: 10.0,
                    friction: 0.6,
                    bounce: 0.0,
                    drag: 0.0,
                    buoyancy: 0.0,
                },
            );
            bodies.release(body, Vec3::ZERO, Vec3::ZERO);
        }
        Ok(bodies)
    }

    fn fall(bodies: &mut RigidBodies, count: usize, frames: usize) -> Vec<Affine3A> {
        let mut places = vec![Affine3A::IDENTITY; count];
        for _ in 0..frames {
            bodies.advance(FRAME, None, |body, place| places[body] = place);
        }
        places
    }

    #[test]
    fn any_number_of_cores_gives_the_same_bits() {
        let run = |cores| fall(&mut piles(600, cores).unwrap(), 600, 40);
        let one = run(1);
        assert!(one.iter().any(|place| place.translation.y > 5.0));
        assert_eq!(one, run(2));
        assert_eq!(one, run(5));
    }

    #[test]
    #[ignore = "a timing"]
    fn cost() {
        for count in [100, 1000, 5000, 20000] {
            for cores in [1, 4, 8] {
                let mut bodies = piles(count, cores).unwrap();
                fall(&mut bodies, count, 5);
                let frames = 200_000 / count.max(5000);
                let begun = Instant::now();
                fall(&mut bodies, count, frames);
                let spent = begun.elapsed().as_secs_f64() * 1e3 / frames as f64;
                println!("{count} boxes, {cores} cores: {spent:.2} ms a frame");
            }
        }
    }
}
