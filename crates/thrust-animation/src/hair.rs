use thrust_asset::{Influence, Locks, Mesh, decode_normal, encode_normal};
use thrust_core::math::{Affine3A, Quat, Vec3};

const RATE: f32 = 240.0;
const MOST_STEPS: f32 = 12.0;
const FARTHEST: f32 = 1.0;
const GIVES_BACK: f32 = 0.9;
const DROWSY: f32 = 0.012;
const PATIENCE: f32 = 0.4;
const GUSTS: f32 = 0.35;
const WIDE: f32 = 1.5;
const STYLING: usize = 720;

#[derive(Clone, Copy, Debug)]
pub struct HairDesc {
    pub stiffness: f32,
    pub drag: f32,
    pub gravity: f32,
    pub radius: f32,
    pub friction: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Capsule {
    pub ends: [Vec3; 2],
    pub radius: f32,
}

#[derive(Clone, Copy, Debug)]
struct Point {
    place: Vec3,
    speed: Vec3,
}

#[derive(Clone, Debug)]
pub struct Hair {
    pub desc: HairDesc,
    locks: Locks,
    points: Vec<Point>,
    turns: Vec<Quat>,
    room: Vec<f32>,
    before: Vec<Capsule>,
    head: Affine3A,
    time: f32,
    still: f32,
    fresh: bool,
}

struct Step<'a> {
    delta: f32,
    share: f32,
    push: Vec3,
    wind: Vec3,
    capsules: &'a [Capsule],
}

impl Default for HairDesc {
    fn default() -> Self {
        Self {
            stiffness: 14.0,
            drag: 2.5,
            gravity: 9.81,
            radius: 0.006,
            friction: 0.3,
        }
    }
}

fn axis(capsule: &Capsule, place: Vec3) -> Vec3 {
    let [from, to] = capsule.ends;
    let way = to - from;
    let along = (place - from).dot(way) / way.length_squared().max(1e-12);
    from + way * along.clamp(0.0, 1.0)
}

fn blend(before: &Capsule, now: &Capsule, share: f32) -> Capsule {
    Capsule {
        ends: [0, 1].map(|end| before.ends[end].lerp(now.ends[end], share)),
        radius: now.radius,
    }
}

impl Hair {
    pub fn new(desc: HairDesc, locks: Locks) -> Self {
        let start = Point {
            place: Vec3::ZERO,
            speed: Vec3::ZERO,
        };
        Self {
            desc,
            points: vec![start; locks.lines.len()],
            turns: vec![Quat::IDENTITY; locks.lines.len()],
            room: Vec::new(),
            before: Vec::new(),
            head: Affine3A::IDENTITY,
            time: 0.0,
            still: 0.0,
            fresh: true,
            locks,
        }
    }

    pub fn reset(&mut self) {
        self.fresh = true;
    }

    pub fn is_still(&self) -> bool {
        self.still >= PATIENCE
    }

    pub fn shift(&mut self, way: Vec3) {
        self.points.iter_mut().for_each(|point| point.place -= way);
        for capsule in &mut self.before {
            capsule.ends = capsule.ends.map(|end| end - way);
        }
        self.head.translation -= thrust_core::math::Vec3A::from(way);
    }

    pub fn style(&mut self, softness: f32, capsules: &[Capsule], hair: &mut Mesh, influences: &[Influence]) {
        let desc = self.desc;
        self.desc.stiffness = softness;
        self.settle(&Affine3A::IDENTITY, capsules);
        let lift = -Vec3::Y * desc.gravity;
        for _ in 0..STYLING {
            let step = Step {
                delta: 1.0 / RATE,
                share: 1.0,
                push: lift,
                wind: Vec3::ZERO,
                capsules,
            };
            for lock in 0..self.locks.count() {
                self.bend(lock, &Affine3A::IDENTITY, Quat::IDENTITY, &step);
            }
        }
        let mut bones = vec![Affine3A::IDENTITY; self.locks.bones()];
        self.write(&mut bones);
        for (vertex, influence) in hair.vertices.iter_mut().zip(influences) {
            let held = influence.binds.iter().zip(influence.weights);
            let held = held.map(|(bone, weight)| (&bones[*bone as usize], f32::from(weight) / 65535.0));
            let place = Vec3::from(vertex.position);
            let normal = Vec3::from(decode_normal(vertex.normal));
            let moved = held
                .clone()
                .map(|(bone, share)| bone.transform_point3(place) * share);
            let turned = held.map(|(bone, share)| bone.transform_vector3(normal) * share);
            vertex.position = moved.sum::<Vec3>().to_array();
            vertex.normal = encode_normal(turned.sum::<Vec3>().normalize_or(normal).to_array());
        }
        for (line, point) in self.locks.lines.iter_mut().zip(&self.points) {
            *line = point.place;
        }
        self.desc = desc;
        self.fresh = true;
    }

    pub fn places(&self) -> impl ExactSizeIterator<Item = Vec3> + '_ {
        self.points.iter().map(|point| point.place)
    }

    fn settle(&mut self, head: &Affine3A, capsules: &[Capsule]) {
        let (_, turn, _) = head.to_scale_rotation_translation();
        for (point, rest) in self.points.iter_mut().zip(&self.locks.lines) {
            *point = Point {
                place: head.transform_point3(*rest),
                speed: Vec3::ZERO,
            };
        }
        self.turns.fill(turn);
        self.room.clear();
        for (point, spread) in self.points.iter().zip(&self.locks.spread) {
            let reach = |capsule: &Capsule| {
                let away = point.place.distance(axis(capsule, point.place));
                away.min(capsule.radius + self.desc.radius + spread * WIDE)
            };
            self.room.extend(capsules.iter().map(reach));
        }
        self.before.clear();
        self.before.extend_from_slice(capsules);
        self.head = *head;
        self.fresh = false;
        self.still = 0.0;
    }

    pub fn sway(&mut self, head: &Affine3A, capsules: &[Capsule], wind: Vec3, delta: f32) {
        let jump = head.translation.distance(self.head.translation) > FARTHEST;
        if self.fresh || jump || self.before.len() != capsules.len() {
            return self.settle(head, capsules);
        }
        if delta <= 0.0 {
            return;
        }
        if *head != self.head || self.before != capsules || wind != Vec3::ZERO {
            self.still = 0.0;
        } else if self.is_still() {
            return;
        }
        self.time = (self.time + delta) % 1000.0;
        let steps = (delta * RATE).ceil().clamp(1.0, MOST_STEPS);
        let (size, turn, place) = head.to_scale_rotation_translation();
        let (_, turn_before, place_before) = self.head.to_scale_rotation_translation();
        let mut fastest = 0.0_f32;
        for step in 1..=steps as usize {
            let share = step as f32 / steps;
            let turn = turn_before.slerp(turn, share);
            let head = Affine3A::from_scale_rotation_translation(size, turn, place_before.lerp(place, share));
            let step = Step {
                delta: delta.min(MOST_STEPS / RATE) / steps,
                share,
                push: (turn * Vec3::Y - Vec3::Y) * self.desc.gravity,
                wind,
                capsules,
            };
            for lock in 0..self.locks.count() {
                fastest = fastest.max(self.bend(lock, &head, turn, &step));
            }
        }
        self.before.copy_from_slice(capsules);
        self.head = *head;
        self.still = if fastest < DROWSY { self.still + delta } else { 0.0 };
    }

    fn keep_out(&self, point: usize, from: Vec3, mut place: Vec3, step: &Step) -> Vec3 {
        let count = step.capsules.len();
        for (index, now) in step.capsules.iter().enumerate() {
            let capsule = blend(&self.before[index], now, step.share);
            let reach = self.room[point * count + index];
            let out = place - axis(&capsule, place);
            let away = out.length();
            if away < reach && away > 1e-6 {
                let normal = out / away;
                place += normal * (reach - away);
                let slid = place - from;
                place -= (slid - normal * slid.dot(normal)) * self.desc.friction;
            }
        }
        place
    }

    fn bend(&mut self, lock: usize, head: &Affine3A, turn: Quat, step: &Step) -> f32 {
        let (delta, count) = (step.delta, self.locks.points);
        let first = lock * count;
        let size = head.matrix3.x_axis.length();
        let pull = (self.desc.stiffness * delta).powi(2);
        let pull = pull / (1.0 + pull);
        let slows = 1.0 / (1.0 + self.desc.drag * delta);
        let gust = 1.0 + GUSTS * (self.time * 5.0 + lock as f32 * 2.4).sin();
        let wind = step.wind * gust;
        self.points[first] = Point {
            place: head.transform_point3(self.locks.lines[first]),
            speed: Vec3::ZERO,
        };
        let (mut frame, mut fastest) = (turn, 0.0_f32);
        for index in first + 1..first + count {
            let above = self.points[index - 1].place;
            let arm = (self.locks.lines[index] - self.locks.lines[index - 1]) * size;
            let (arm, length) = (frame * arm, arm.length().max(1e-6));
            let Point { place: from, speed } = self.points[index];
            let speed = (speed + step.push * delta - wind) * slows + wind;
            let free = from + speed * delta;
            let free = free + (above + arm - free) * pull;
            let straight = |place: Vec3| above + (place - above).normalize_or(arm / length) * length;
            let held = straight(free);
            let mut place = self.keep_out(index, from, held, step);
            if place != held {
                place = straight(place);
                place = self.keep_out(index, place, place, step);
            }
            if index > first + 1 {
                self.points[index - 1].speed += (free - held) * (GIVES_BACK / delta);
            }
            let speed = (place - from) / delta;
            self.points[index] = Point { place, speed };
            fastest = fastest.max(speed.length());
            let way = (place - above).normalize_or(arm / length);
            frame = (Quat::from_rotation_arc(arm / length, way) * frame).normalize();
            self.turns[index] = frame;
        }
        fastest
    }

    pub fn write(&self, bones: &mut [Affine3A]) {
        let back = self.head.inverse();
        let (_, turn, _) = self.head.to_scale_rotation_translation();
        let count = self.locks.points;
        let mut bones = bones.iter_mut();
        if let Some(bone) = bones.next() {
            *bone = Affine3A::IDENTITY;
        }
        let pieces = (0..self.points.len()).filter(|index| !index.is_multiple_of(count));
        for (index, bone) in pieces.zip(bones) {
            let turned = (turn.inverse() * self.turns[index]).normalize();
            let start = back.transform_point3(self.points[index - 1].place);
            let moved = start - turned * self.locks.lines[index - 1];
            *bone = Affine3A::from_rotation_translation(turned, moved);
        }
    }
}

#[cfg(test)]
mod tests;
