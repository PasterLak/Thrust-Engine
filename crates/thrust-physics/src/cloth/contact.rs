use super::{Cloth, SUBSTEP, Wind};
use crate::rigid::RigidBodies;
use thrust_core::math::Vec3;

const GRIP: f32 = 0.5;
const STILL: f32 = 0.03;
const CREEP: f32 = 0.004;
const PATIENCE: f32 = 0.6;
const RECOIL: f32 = 0.2;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Touch {
    pub sample: usize,
    pub mover: usize,
    pub place: Vec3,
    pub normal: Vec3,
    pub velocity: Vec3,
    pub push: Vec3,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Mover {
    pub body: Option<usize>,
    pub inverse_mass: f32,
    pub shift: Vec3,
    pub speed: Vec3,
    pub before: Vec3,
}

#[derive(Default)]
pub(super) struct Rest {
    pub(super) time: f32,
    touches: usize,
    pub places: Vec<Vec3>,
}

impl Mover {
    pub fn fixed() -> Self {
        Self {
            body: None,
            inverse_mass: 0.0,
            shift: Vec3::ZERO,
            speed: Vec3::ZERO,
            before: Vec3::ZERO,
        }
    }
}

pub(super) struct Pin {
    pub index: usize,
    pub from: Vec3,
    pub goal: Vec3,
}

fn corners_of(columns: usize, count: usize, sample: usize) -> [usize; 4] {
    if sample < count {
        return [sample; 4];
    }
    let cell = sample - count;
    let first = cell / columns * (columns + 1) + cell % columns;
    [first, first + 1, first + columns + 1, first + columns + 2]
}

impl Cloth {
    pub fn loosen(&mut self) {
        self.tethered = false;
        self.keep_off_itself();
        self.free.fill(1.0);
        for pin in &self.pins {
            self.free[pin.index] = 0.0;
        }
    }

    pub fn pin(&mut self, index: usize, place: Option<Vec3>) {
        let stride = self.desc.cells[0] + 1;
        let known = self.pins.iter().position(|pin| pin.index == index);
        let Some(goal) = place else {
            if let Some(known) = known {
                self.pins.swap_remove(known);
                let hoist = self.tethered && index.is_multiple_of(stride);
                self.free[index] = f32::from(!hoist);
                self.rest.time = 0.0;
            }
            return;
        };
        if self.tethered && index.is_multiple_of(stride) {
            return;
        }
        let goal = if self.tethered {
            let hoist = self.positions[index - index % stride];
            let limit = (index % stride) as f32 * self.desc.size.x / self.desc.cells[0] as f32;
            hoist + (goal - hoist).clamp_length_max(limit)
        } else {
            goal
        };
        self.free[index] = 0.0;
        match known {
            Some(known) => self.pins[known].goal = goal,
            None => self.pins.push(Pin {
                index,
                from: self.positions[index],
                goal,
            }),
        }
    }

    pub fn nearest(&self, point: Vec3, reach: f32) -> Option<usize> {
        let distances = self.positions.iter().map(|place| place.distance_squared(point));
        let (index, distance) = distances.enumerate().min_by(|a, b| a.1.total_cmp(&b.1))?;
        (distance <= reach * reach).then_some(index)
    }

    pub fn advance_among(&mut self, delta: f32, wind: Wind, bodies: &mut RigidBodies) {
        let cell = self.desc.size.x / self.desc.cells[0] as f32;
        self.get_wet(bodies);
        self.sample();
        bodies.feel(
            &self.samples,
            &mut self.outside,
            [cell, delta],
            &mut self.touches,
            &mut self.movers,
        );
        if self.may_rest(delta, wind) {
            self.touches.clear();
            self.leave_water(bodies);
            return;
        }
        self.advance(delta, wind);
        let strength = 1.0 / (self.inverse_mass * SUBSTEP);
        for touches in self.touches.chunk_by(|a, b| a.mover == b.mover) {
            if let Some(body) = self.movers[touches[0].mover].body {
                bodies.press(body, touches, strength);
            }
        }
        self.touches.clear();
        self.leave_water(bodies);
    }

    fn sample(&mut self) {
        let [columns, rows] = self.desc.cells;
        let count = self.positions.len();
        self.samples.clear();
        self.samples.reserve_exact(count + columns * rows);
        self.samples.extend_from_slice(&self.positions);
        for sample in count..count + columns * rows {
            let places = corners_of(columns, count, sample).map(|corner| self.positions[corner]);
            self.samples.push(places.iter().sum::<Vec3>() * 0.25);
        }
    }

    pub fn is_resting(&self) -> bool {
        self.rest.time >= PATIENCE
    }

    fn keeps_place(&self) -> bool {
        let mut places = self.positions.iter().zip(&self.rest.places);
        self.rest.places.len() == self.positions.len()
            && places.all(|(now, then)| now.distance_squared(*then) < CREEP * CREEP)
    }

    fn may_rest(&mut self, delta: f32, wind: Wind) -> bool {
        let slow = |speed: &Vec3| speed.length_squared() < STILL * STILL;
        let calm = wind.velocity == Vec3::ZERO
            && !self.wet.stirred
            && self.touches.len().abs_diff(self.rest.touches) <= self.touches.len() / 50
            && self.pins.iter().all(|pin| pin.from == pin.goal)
            && self.touches.iter().all(|touch| slow(&touch.velocity))
            && (self.is_resting() || self.keeps_place());
        self.rest.touches = self.touches.len();
        self.rest.time = if calm { self.rest.time + delta } else { 0.0 };
        if !calm {
            self.rest.places.clone_from(&self.positions);
        }
        self.is_resting()
    }

    pub(super) fn move_pins(&mut self, share: f32) {
        for pin in &self.pins {
            self.positions[pin.index] = pin.from.lerp(pin.goal, share);
        }
    }

    pub(super) fn settle_pins(&mut self) {
        for pin in &mut self.pins {
            pin.from = pin.goal;
        }
    }

    pub(super) fn leave_things(&mut self, left: f32) {
        for mover in &mut self.movers {
            mover.shift += mover.speed * SUBSTEP;
            mover.before = mover.shift;
        }
        for touch in &mut self.touches {
            let mover = &mut self.movers[touch.mover];
            let count = self.positions.len();
            let corners = corners_of(self.desc.cells[0], count, touch.sample);
            let parts = if touch.sample < count { 1 } else { 4 };
            let corners = &corners[..parts];
            let mean =
                |places: &[Vec3]| corners.iter().map(|corner| places[*corner]).sum::<Vec3>() / parts as f32;
            let free = corners.iter().map(|corner| self.free[*corner]).sum::<f32>();
            if free == 0.0 {
                continue;
            }
            let start = mean(&self.positions);
            let depth = (touch.place + mover.shift - touch.velocity * left - start).dot(touch.normal);
            if depth <= 0.0 {
                continue;
            }
            let lifted = start + touch.normal * depth;
            let slide = lifted - mean(&self.previous) - (touch.velocity + mover.speed) * SUBSTEP;
            let slide = slide.reject_from_normalized(touch.normal);
            let stopped = lifted - slide.clamp_length_max(GRIP * depth);
            let inverse_mass = self.inverse_mass / free;
            let share = inverse_mass / (inverse_mass + mover.inverse_mass);
            let moved = (stopped - start) * share;
            let leaves = (touch.velocity + mover.speed).dot(touch.normal) < -0.02;
            let recoil = if leaves { RECOIL } else { 1.0 };
            touch.push += moved * (recoil * free);
            for corner in corners {
                self.positions[*corner] += moved * self.free[*corner];
            }
            mover.shift -= (stopped - start) * ((1.0 - share) * recoil);
        }
        for mover in &mut self.movers {
            mover.speed += (mover.shift - mover.before) / SUBSTEP;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BodyDesc, ClothDesc, Shape, Surroundings};
    use thrust_core::math::{Quat, vec2, vec3};

    const CALM: Wind = Wind {
        velocity: Vec3::ZERO,
        turbulence: 0.0,
    };
    const SIDE: usize = 24;

    fn sheet(height: f32) -> Cloth {
        let mut sheet = Cloth::new(ClothDesc {
            cells: [SIDE; 2],
            size: vec2(1.0, 1.0),
            mass_per_area: 0.2,
            bend_compliance: 0.4,
            hoist: vec3(-0.5, height, -0.5),
            edge: Vec3::Z,
            fly: Vec3::X,
            pole_radius: 0.0,
        });
        sheet.loosen();
        sheet
    }

    fn room() -> RigidBodies {
        let mut bodies = RigidBodies::new(0.2, 1.7);
        bodies.surround(Surroundings {
            water: None,
            fastest: 15.0,
        });
        bodies.add_wall(vec3(0.0, -0.5, 0.0), vec3(4.0, 0.5, 4.0), 0.0);
        bodies
    }

    fn ball(bodies: &mut RigidBodies, height: f32) -> usize {
        bodies.add(
            &Shape::ball(Vec3::ZERO, 0.12),
            BodyDesc {
                rotation: Quat::IDENTITY,
                position: vec3(0.0, height, 0.0),
                mass: 0.4,
                friction: 0.7,
                bounce: 0.2,
                drag: 0.25,
                buoyancy: 0.0,
            },
        )
    }

    fn play(cloth: &mut Cloth, bodies: &mut RigidBodies, seconds: f32) {
        for _ in 0..(seconds * 90.0) as usize {
            bodies.advance(1.0 / 90.0, None, |_, _| {});
            cloth.advance_among(1.0 / 90.0, CALM, bodies);
        }
    }

    #[test]
    fn a_sheet_falls_over_a_table_and_stays_there() {
        let mut bodies = room();
        bodies.add_wall(vec3(0.0, 0.35, 0.0), vec3(0.25, 0.35, 0.25), 0.0);
        let mut cloth = sheet(0.9);
        play(&mut cloth, &mut bodies, 3.0);
        let middle = cloth.positions()[(SIDE + 1) * (SIDE / 2) + SIDE / 2];
        assert!((middle - vec3(0.0, 0.7, 0.0)).length() < 0.05, "{middle}");
        let corner = cloth.positions()[0];
        assert!(corner.y < 0.5, "{corner}");
        for place in cloth.positions() {
            let inside = place.x.abs() < 0.24 && place.z.abs() < 0.24 && place.y < 0.69;
            assert!(!inside && place.y > -0.01, "{place}");
        }
    }

    #[test]
    fn a_sheet_dragged_over_a_table_stays_above_it() {
        let mut bodies = room();
        let (middle, half) = (vec3(0.0, 0.7, 0.0), vec3(0.35, 0.02, 0.35));
        bodies.add_wall(middle, half, 0.0);
        let mut cloth = sheet(0.9);
        play(&mut cloth, &mut bodies, 2.0);
        let mut deepest = 0.0f32;
        let start = cloth.positions()[SIDE];
        for frame in 0..180 {
            let share = frame as f32 / 90.0;
            let goal = start + vec3(-0.5 * share, 0.45 * (share * 3.0).sin().abs(), 0.6 * share);
            let slack = cloth.slack(&[(SIDE, goal)]);
            cloth.pin(SIDE, Some(goal + slack));
            play(&mut cloth, &mut bodies, 0.012);
            for place in cloth.positions().iter().filter(|place| **place != goal + slack) {
                let inside = half - (*place - middle).abs();
                deepest = deepest.max(inside.min_element());
            }
        }
        assert!(deepest < 0.004, "{deepest}");
        cloth.pin(SIDE, None);
        play(&mut cloth, &mut bodies, 5.0);
        assert!(cloth.is_resting());
        for quad in 0..SIDE * SIDE {
            let corners = corners_of(SIDE, (SIDE + 1) * (SIDE + 1), quad + (SIDE + 1) * (SIDE + 1));
            let place = corners
                .map(|corner| cloth.positions()[corner])
                .iter()
                .sum::<Vec3>()
                * 0.25;
            let inside = half - (place - middle).abs();
            assert!(inside.min_element() < 0.004, "{place}");
        }
    }

    #[test]
    fn a_sheet_held_at_its_corners_carries_a_ball() {
        let mut bodies = room();
        let ball = ball(&mut bodies, 1.3);
        bodies.release(ball, Vec3::ZERO, Vec3::ZERO);
        let mut cloth = sheet(1.0);
        for index in [0, SIDE, SIDE * (SIDE + 1), (SIDE + 1) * (SIDE + 1) - 1] {
            let place = cloth.positions()[index] * vec3(0.8, 1.0, 0.8);
            cloth.pin(index, Some(place));
        }
        play(&mut cloth, &mut bodies, 4.0);
        let place = bodies.place(ball).translation;
        assert!(place.y > 0.4 && place.y < 1.0, "{place}");
        assert!(bodies.velocity(ball).length() < 0.5, "{}", bodies.velocity(ball));
    }

    #[test]
    fn a_hand_pushes_a_curtain_while_the_room_sleeps() {
        let mut bodies = room();
        let pusher = bodies.add_pusher(0.02);
        let mut curtain = Cloth::new(ClothDesc {
            hoist: vec3(-0.5, 2.0, 0.0),
            edge: Vec3::X,
            fly: Vec3::NEG_Y,
            ..sheet(1.0).desc
        });
        play(&mut curtain, &mut bodies, 6.0);
        assert!(curtain.is_resting());
        for step in 0..90 {
            let ahead = 0.2 - (step as f32 * 0.01).min(0.5);
            bodies.push(pusher, Some(vec3(0.0, 1.3, ahead)));
            play(&mut curtain, &mut bodies, 0.012);
        }
        let hand = vec3(0.0, 1.3, -0.3);
        assert!(
            curtain
                .positions()
                .iter()
                .any(|place| place.distance(hand) < 0.06)
        );
        assert!(
            curtain
                .positions()
                .iter()
                .all(|place| place.distance(hand) > 0.02)
        );
        bodies.push(pusher, None);
        play(&mut curtain, &mut bodies, 8.0);
        let last = curtain.positions()[SIDE];
        assert!(last.z.abs() < 0.12 && last.y < 1.1, "{last}");
    }

    #[test]
    fn a_held_corner_follows_the_hand_and_falls_when_let_go() {
        let mut bodies = room();
        let mut cloth = sheet(0.5);
        let index = cloth.nearest(vec3(-0.5, 0.5, -0.5), 0.05).unwrap();
        for step in 0..180 {
            cloth.pin(index, Some(vec3(-0.5, 0.5 + step as f32 * 0.005, -0.5)));
            play(&mut cloth, &mut bodies, 0.012);
        }
        assert!((cloth.positions()[index].y - 1.395).abs() < 1e-3);
        assert!(cloth.positions().iter().any(|place| place.y < 0.6));
        cloth.pin(index, None);
        play(&mut cloth, &mut bodies, 3.0);
        assert!(cloth.positions()[index].y < 0.1);
    }

    #[test]
    #[ignore = "timing"]
    fn cost_among_things() {
        let mut bodies = room();
        bodies.add_wall(vec3(0.0, 0.35, 0.0), vec3(0.25, 0.35, 0.25), 0.0);
        ball(&mut bodies, 0.85);
        let mut cloth = sheet(1.1);
        let mut spent = [0.0f32; 3];
        for _ in 0..450 {
            let start = std::time::Instant::now();
            bodies.advance(1.0 / 90.0, None, |_, _| {});
            spent[0] += start.elapsed().as_secs_f32();
            let start = std::time::Instant::now();
            bodies.feel(
                &cloth.samples,
                &mut cloth.outside,
                [1.0 / SIDE as f32, 0.011],
                &mut cloth.touches,
                &mut cloth.movers,
            );
            spent[1] += start.elapsed().as_secs_f32();
            let start = std::time::Instant::now();
            cloth.advance_among(1.0 / 90.0, CALM, &mut bodies);
            spent[2] += start.elapsed().as_secs_f32();
        }
        let [bodies, touches, whole] = spent.map(|spent| spent * 1000.0 / 450.0);
        println!("bodies {bodies:.3} ms, touches {touches:.3} ms, cloth with touches {whole:.3} ms");
    }
}
