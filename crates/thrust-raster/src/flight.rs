use thrust_core::bytemuck::{Pod, Zeroable};
use thrust_core::math::Vec3;
use thrust_scene::{Impact, ParticleKind};

pub(crate) const GRAVITY: f32 = 9.81;
pub(crate) const NEVER: f32 = 1e6;
const LEAST_DRAG: f32 = 0.02;
const SEARCH: usize = 24;
const BOUNCES: usize = 4;
const SLOWEST: f32 = 0.25;
const ABOVE: f32 = 0.004;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct Speck {
    pub position: Vec3,
    pub birth: f32,
    pub velocity: Vec3,
    pub life: f32,
    pub light: Vec3,
    pub floor: f32,
    pub kind: f32,
    pub seed: f32,
    pub landing: f32,
    pub origin: f32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Flight {
    pub place: Vec3,
    pub speed: Vec3,
    pub moving: f32,
    pub gone: bool,
}

pub(crate) fn resistance(kind: &ParticleKind) -> f32 {
    (kind.drag.max(0.0) + kind.wind.max(0.0)).max(LEAST_DRAG)
}

fn height(start: f32, speed: f32, pull: f32, drag: f32, time: f32) -> f32 {
    let last = -pull / drag;
    start + last * time + (speed - last) * (1.0 - (-drag * time).exp()) / drag
}

pub(crate) fn landing(start: f32, speed: f32, pull: f32, drag: f32, floor: f32, life: f32) -> f32 {
    let stride = life / SEARCH as f32;
    let above = |time: f32| height(start, speed, pull, drag, time) > floor;
    let Some(step) = (1..=SEARCH).find(|step| !above(*step as f32 * stride)) else {
        return NEVER;
    };
    let (mut low, mut high) = ((step - 1) as f32 * stride, step as f32 * stride);
    for _ in 0..12 {
        let middle = (low + high) * 0.5;
        if above(middle) {
            low = middle;
        } else {
            high = middle;
        }
    }
    low
}

pub(crate) fn flight(speck: &Speck, kind: &ParticleKind, wind: Vec3, back: Vec3, age: f32) -> Flight {
    let (drag, pull) = (resistance(kind), kind.gravity * GRAVITY);
    let last = wind * (kind.wind.max(0.0) / drag) - Vec3::Y * (pull / drag);
    let mut time = age.clamp(0.0, speck.landing);
    let slowed = (-drag * time).exp();
    let thrown = speck.velocity - last;
    let mut place = speck.position - back + last * time + thrown * ((1.0 - slowed) / drag);
    let mut speed = last + thrown * slowed;
    let (mut moving, mut gone) = (time, false);
    if age > speck.landing {
        let kept = match kind.impact {
            Impact::Bounce(share) => share.clamp(0.01, 1.0),
            Impact::Stick => 0.0,
            Impact::Pass | Impact::Vanish => {
                gone = true;
                0.0
            }
        };
        place.y = speck.floor - back.y + ABOVE;
        time = age - speck.landing;
        let mut resting = true;
        for _ in 0..BOUNCES {
            speed = Vec3::new(speed.x * 0.7, -speed.y, speed.z * 0.7) * kept;
            if speed.length() < SLOWEST {
                break;
            }
            let whole = 2.0 * speed.y / pull.max(0.001);
            let passed = time.min(whole);
            place += speed * passed - Vec3::Y * (0.5 * pull * passed * passed);
            speed.y -= pull * passed;
            moving += passed;
            resting = time >= whole;
            time -= whole;
            if !resting {
                break;
            }
        }
        if resting {
            speed = Vec3::ZERO;
        }
    }
    Flight {
        place,
        speed,
        moving,
        gone,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_speck_lands_where_small_steps_take_it() {
        for (speed, drag) in [(3.0, 0.2), (-1.0, 1.6), (0.0, LEAST_DRAG)] {
            let time = landing(2.0, speed, GRAVITY, drag, 0.5, 6.0);
            let (mut y, mut velocity, mut passed) = (2.0f32, speed, 0.0f32);
            while y > 0.5 {
                let delta = 1e-4;
                velocity -= (GRAVITY + drag * velocity) * delta;
                y += velocity * delta;
                passed += delta;
            }
            assert!((time - passed).abs() < 0.01, "{time} {passed}");
        }
        assert_eq!(landing(2.0, 1.0, -0.5, 0.5, 0.0, 3.0), NEVER);
    }

    #[test]
    fn a_flight_joins_its_bounces_and_comes_to_rest() {
        let kind = ParticleKind {
            impact: Impact::Bounce(0.5),
            wind: 0.4,
            ..ParticleKind::default()
        };
        let wind = Vec3::new(2.0, 0.0, 1.0);
        let start = Vec3::new(0.0, 2.0, 0.0);
        let velocity = Vec3::new(1.0, 3.0, -1.0);
        let pull = kind.gravity * GRAVITY;
        let speck = Speck {
            position: start,
            velocity,
            landing: landing(start.y, velocity.y, pull, resistance(&kind), 0.0, 8.0),
            life: 8.0,
            ..Speck::zeroed()
        };
        let mut last = start;
        for step in 1..=800 {
            let now = flight(&speck, &kind, wind, Vec3::ZERO, step as f32 * 0.01);
            assert!(now.place.distance(last) < 0.12, "{step} {last} {}", now.place);
            assert!(now.place.y > -0.01 && !now.gone);
            last = now.place;
        }
        let rest = flight(&speck, &kind, wind, Vec3::ZERO, 7.9);
        assert_eq!(rest.speed, Vec3::ZERO);
        assert!(rest.moving < 7.0);
    }
}
