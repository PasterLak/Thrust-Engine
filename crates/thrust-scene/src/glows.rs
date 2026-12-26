use crate::particles::{Burst, ParticleKind};
use thrust_core::math::Vec3;

const SAME_PLACE: f32 = 1.0;
const FARTHEST: f32 = 200.0;
const FAINT: f32 = 0.01;

#[derive(Clone, Copy, Debug)]
pub struct Shine {
    pub origin: Vec3,
    pub reach: f32,
    pub peak: f32,
    pub radius: f32,
    kind: usize,
    power: f32,
    life: f32,
    until: f64,
}

pub struct Glows {
    slots: Vec<Option<Shine>>,
}

fn brightness(kind: &ParticleKind, burst: &Burst) -> f32 {
    let color = kind.color[0].max(kind.color[1]).max_element();
    let radius = kind.size[0].max(kind.size[1]) * 0.65;
    let swept = burst.speed[0].max(burst.speed[1]) * kind.stretch;
    kind.glow * color * radius * (radius + swept * std::f32::consts::FRAC_2_PI) / 3.0
}

fn travel(kind: &ParticleKind, burst: &Burst) -> f32 {
    let life = burst.life[0].max(burst.life[1]);
    let thrown = burst.speed[0].max(burst.speed[1]) * life;
    let fallen = 0.5 * 9.81 * kind.gravity.abs() * life * life;
    (burst.radius + thrown + fallen + kind.wind.min(1.0) * 6.0 * life).clamp(0.1, FARTHEST)
}

impl Glows {
    pub fn new(count: usize) -> Self {
        Self {
            slots: vec![None; count],
        }
    }

    fn choose(&self, burst: &Burst) -> Option<usize> {
        let near = burst.radius.max(SAME_PLACE);
        let gap = |slot: &Option<Shine>| {
            slot.filter(|glow| glow.kind == burst.kind)
                .map(|glow| glow.origin.distance(burst.position))
        };
        let gaps = || {
            let slots = self.slots.iter().enumerate();
            slots.filter_map(|(index, slot)| Some((index, gap(slot)?)))
        };
        let nearest = gaps().min_by(|a, b| a.1.total_cmp(&b.1));
        nearest
            .filter(|(_, gap)| *gap <= near)
            .map(|(index, _)| index)
            .or_else(|| self.slots.iter().position(Option::is_none))
            .or(nearest.map(|(index, _)| index))
    }

    pub fn join(&mut self, kind: &ParticleKind, burst: &Burst, clock: f64) -> Option<usize> {
        if kind.glow <= 0.0 || kind.model.is_some() {
            return None;
        }
        let index = self.choose(burst)?;
        let life = burst.life[0].max(burst.life[1]);
        let peak = brightness(kind, burst);
        let glow = self.slots[index].get_or_insert(Shine {
            kind: burst.kind,
            origin: burst.position,
            reach: 0.0,
            peak,
            power: 0.0,
            life,
            radius: 0.0,
            until: 0.0,
        });
        let gap = glow.origin.distance(burst.position);
        glow.reach = glow.reach.max(travel(kind, burst) + gap).min(FARTHEST);
        glow.peak = glow.peak.max(peak);
        glow.life = glow.life.max(life);
        glow.power += peak * burst.count as f32;
        glow.until = glow.until.max(clock + f64::from(life) + 0.1);
        Some(index)
    }

    pub fn pass(&mut self, delta: f32, clock: f64) {
        for slot in &mut self.slots {
            if slot.is_some_and(|glow| glow.until < clock) {
                *slot = None;
            }
            let Some(glow) = slot else { continue };
            glow.power *= (-delta / glow.life.max(1e-3)).exp();
            let wanted = (glow.power * 2.0 / FAINT).sqrt().max(0.5);
            if wanted > glow.radius || wanted < glow.radius * 0.4 {
                glow.radius = wanted * 1.25;
            }
        }
    }

    pub fn slots(&self) -> &[Option<Shine>] {
        &self.slots
    }

    pub fn shift(&mut self, way: Vec3) {
        for glow in self.slots.iter_mut().flatten() {
            glow.origin -= way;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use thrust_core::math::vec3;

    fn fire() -> ParticleKind {
        ParticleKind {
            glow: 20.0,
            ..ParticleKind::default()
        }
    }

    fn at(x: f32) -> Burst {
        Burst {
            count: 10,
            position: vec3(x, 0.0, 0.0),
            ..Burst::default()
        }
    }

    #[test]
    fn a_stream_keeps_its_lamp_and_other_places_get_their_own() {
        let mut glows = Glows::new(2);
        assert_eq!(glows.join(&fire(), &at(0.0), 0.0), Some(0));
        assert_eq!(glows.join(&fire(), &at(0.5), 0.1), Some(0));
        assert_eq!(glows.join(&fire(), &at(9.0), 0.1), Some(1));
        assert_eq!(glows.join(&fire(), &at(8.0), 0.1), Some(1));
        assert_eq!(glows.join(&fire(), &at(6.0), 0.1), Some(1));
        let dark = ParticleKind::default();
        assert_eq!(glows.join(&dark, &at(0.0), 0.1), None);
        glows.pass(1.5, 1.5);
        assert!(glows.slots().iter().all(Option::is_none));
    }

    #[test]
    fn every_particle_stays_inside_the_bounds_of_its_lamp() {
        let kind = fire();
        let burst = Burst {
            speed: [2.0, 6.0],
            life: [1.0, 2.0],
            ..at(1.0)
        };
        let mut glows = Glows::new(1);
        glows.join(&kind, &burst, 0.0);
        glows.pass(0.0, 0.0);
        let glow = glows.slots()[0].unwrap();
        for step in 0..=20 {
            let time = step as f32 * 0.1;
            let place = burst.position + vec3(1.0, 1.0, 0.0).normalize() * (6.0 * time);
            let place = place - Vec3::Y * (0.5 * 9.81 * time * time);
            assert!(place.distance(glow.origin) <= glow.reach + glow.radius);
        }
    }

    #[test]
    fn a_steady_fire_does_not_move_its_bounds() {
        let mut glows = Glows::new(1);
        let mut seen = Vec::new();
        for frame in 0..600 {
            glows.join(&fire(), &at(0.0), f64::from(frame) / 60.0);
            glows.pass(1.0 / 60.0, f64::from(frame) / 60.0);
            seen.push(glows.slots()[0].map(|glow| (glow.origin, glow.reach, glow.radius)));
        }
        assert!(seen[300..].windows(2).all(|pair| pair[0] == pair[1]));
    }
}
