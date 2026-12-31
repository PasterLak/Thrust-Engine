use crate::travel::{Root, Travel};
use crate::{Footage, Pose, Stride};
use thrust_asset::Skeleton;
use thrust_core::math::{Quat, Vec2, Vec3};

pub const MOST_CLIPS: usize = 16;
const LEAST: f32 = 1e-3;
const CREEP: f32 = 0.05;
const PACES: [f32; 2] = [0.45, 1.6];
const LANDED: f32 = 0.8;

#[derive(Clone, Debug)]
pub enum Motion {
    Clip(usize),
    Line(Vec<(f32, usize)>),
    Plane(Vec<(Vec2, usize)>),
    Gaits(Vec<usize>),
}

#[derive(Clone, Debug)]
pub struct State {
    pub motion: Motion,
    pub speed: f32,
    pub looped: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Cue {
    pub clip: usize,
    pub time: f32,
    pub name: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Step {
    pub offset: Vec3,
    pub yaw: f32,
    pub ended: bool,
}

#[derive(Clone, Copy, Default)]
struct Carry {
    place: [Vec3; 2],
    turn: [Vec3; 2],
}

struct Shown {
    pose: Pose,
    before: Pose,
    delta: f32,
    frames: u32,
}

pub struct Player {
    states: Vec<State>,
    cues: Vec<Cue>,
    root: Option<Root>,
    state: usize,
    phase: f32,
    aim: Vec2,
    strides: Vec<Stride>,
    shares: [(usize, f32); MOST_CLIPS],
    scratch: Pose,
    ahead: Pose,
    shown: Shown,
    carry: Vec<Carry>,
    fade: [f32; 2],
    lifted: [bool; 2],
    switched: bool,
}

fn damped(start: Vec3, speed: Vec3, fade: f32) -> Vec3 {
    let keep = |start: f32, speed: f32| {
        if start * speed >= 0.0 {
            0.0
        } else {
            speed.clamp(-5.0 * start.abs() / fade, 5.0 * start.abs() / fade)
        }
    };
    Vec3::new(
        keep(start.x, speed.x),
        keep(start.y, speed.y),
        keep(start.z, speed.z),
    )
}

fn decay(share: f32, fade: f32) -> [f32; 2] {
    let (two, three) = (share * share, share * share * share);
    let (four, five) = (two * two, two * three);
    [
        1.0 - 10.0 * three + 15.0 * four - 6.0 * five,
        (share - 6.0 * three + 8.0 * four - 3.0 * five) * fade,
    ]
}

fn turned(phase: f32, start: f32) -> f32 {
    if start == 0.0 {
        phase
    } else {
        (phase + start).rem_euclid(1.0)
    }
}

fn apart(from: Quat, to: Quat) -> Vec3 {
    let turned = to * from.inverse();
    let turned = if turned.w < 0.0 { -turned } else { turned };
    turned.to_scaled_axis()
}

impl Motion {
    fn shares(&self, aim: Vec2, strides: &[Stride], output: &mut [(usize, f32); MOST_CLIPS]) {
        output.fill((0, 0.0));
        match self {
            Self::Clip(clip) => output[0] = (*clip, 1.0),
            Self::Line(points) => {
                let after = points.partition_point(|(place, _)| *place <= aim.x);
                let last = points.len() - 1;
                let (low, high) = (after.saturating_sub(1), after.min(last));
                let span = points[high].0 - points[low].0;
                let part = if span > 0.0 {
                    ((aim.x - points[low].0) / span).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                output[0] = (points[low].1, 1.0 - part);
                output[1] = (points[high].1, part);
            }
            Self::Plane(points) => surround(points.len(), |index| points[index], aim, output),
            Self::Gaits(clips) => {
                let velocity = |clip: usize| strides.get(clip).map_or(Vec2::ZERO, |stride| stride.velocity);
                surround(
                    clips.len(),
                    |index| (velocity(clips[index]), clips[index]),
                    aim,
                    output,
                );
            }
        }
    }
}

fn surround(
    count: usize,
    point: impl Fn(usize) -> (Vec2, usize),
    aim: Vec2,
    output: &mut [(usize, f32); MOST_CLIPS],
) {
    let count = count.min(MOST_CLIPS);
    let mut whole = 0.0;
    for (index, slot) in output.iter_mut().enumerate().take(count) {
        let (place, clip) = point(index);
        let share = (0..count)
            .filter(|other| *other != index)
            .map(|other| {
                let way = point(other).0 - place;
                1.0 - (aim - place).dot(way) / way.length_squared().max(1e-9)
            })
            .fold(1.0, f32::min)
            .max(0.0);
        *slot = (clip, share);
        whole += share;
    }
    output.iter_mut().for_each(|(_, share)| *share /= whole.max(1e-9));
}

impl Player {
    pub fn new(skeleton: &Skeleton, states: Vec<State>, cues: Vec<Cue>, root: Option<usize>) -> Self {
        let rest = Pose::rest(skeleton);
        Self {
            states,
            cues,
            root: root.map(|joint| Root::new(skeleton, joint)),
            state: 0,
            phase: 0.0,
            aim: Vec2::ZERO,
            strides: Vec::new(),
            shares: [(0, 0.0); MOST_CLIPS],
            scratch: rest.clone(),
            ahead: rest.clone(),
            shown: Shown {
                before: rest.clone(),
                pose: rest,
                delta: 0.0,
                frames: 0,
            },
            carry: vec![Carry::default(); skeleton.joints.len()],
            fade: [1.0, 0.0],
            lifted: [false; 2],
            switched: false,
        }
    }

    pub fn measure(&mut self, skeleton: &Skeleton, clips: &[impl Footage], feet: [usize; 2]) {
        let root = self.root.as_ref();
        let strides = clips
            .iter()
            .map(|clip| Stride::measure(skeleton, clip, feet, root));
        self.strides = strides.collect();
    }

    pub fn strides(&self) -> &[Stride] {
        &self.strides
    }

    pub fn planted(&self) -> [f32; 2] {
        [0, 1].map(|foot| {
            let mut votes = [0.0f32; 2];
            for (clip, share) in self.shares.iter().filter(|(_, share)| *share > LEAST) {
                let Some(stride) = self.strides.get(*clip).filter(|stride| stride.length > CREEP) else {
                    continue;
                };
                let phase = self.phase + self.start_of(*clip);
                votes[usize::from(stride.stands(foot, phase))] += share;
            }
            let whole = votes[0] + votes[1];
            let landing = self.lifted[foot] && self.fade[0] < self.fade[1] * LANDED;
            match whole > 0.0 {
                _ if landing => 0.0,
                true => votes[1] / whole,
                false => 1.0,
            }
        })
    }

    fn start_of(&self, clip: usize) -> f32 {
        match self.states[self.state].motion {
            Motion::Gaits(_) => self.strides.get(clip).map_or(0.0, |stride| stride.start),
            _ => 0.0,
        }
    }

    fn pace(&self, natural: f32) -> f32 {
        if !matches!(self.states[self.state].motion, Motion::Gaits(_)) {
            return natural;
        }
        let shares = self.shares.iter().filter(|(_, share)| *share > LEAST);
        let way = shares.fold(Vec2::ZERO, |way, (clip, share)| {
            let stride = self.strides.get(*clip).copied().unwrap_or_default();
            way + stride.velocity.normalize_or_zero() * (stride.length * share)
        });
        let length = way.length();
        let speed = self.aim.length();
        if speed < CREEP || length < CREEP {
            return natural;
        }
        (speed / length).clamp(natural * PACES[0], natural * PACES[1])
    }

    pub fn state(&self) -> usize {
        self.state
    }

    pub fn phase(&self) -> f32 {
        self.phase
    }

    pub fn aim(&mut self, aim: Vec2) {
        self.aim = aim;
    }

    pub fn go(&mut self, state: usize, fade: f32) {
        if state != self.state {
            self.start(state, fade, 0.0);
        }
    }

    pub fn start(&mut self, state: usize, fade: f32, phase: f32) {
        self.lifted = self.planted().map(|share| share < 0.5);
        self.state = state;
        self.phase = phase;
        self.fade = [0.0, fade];
        self.switched = fade > 0.0;
    }

    pub fn resume(&mut self, from: &Pose, state: usize, fade: f32) {
        self.shown.pose.copy_from(from);
        self.shown.before.copy_from(from);
        self.shown.frames = 1;
        self.start(state, fade, 0.0);
    }

    fn sample(&mut self, skeleton: &Skeleton, clips: &[impl Footage], phase: f32, pose: &mut Pose) {
        let mut sum = 0.0;
        for (clip, share) in self.shares.iter().filter(|(_, share)| *share > LEAST) {
            let (start, clip) = (self.start_of(*clip), &clips[*clip]);
            sum += share;
            let first = sum == *share;
            let target = if first { &mut *pose } else { &mut self.scratch };
            target.reset(skeleton);
            target.sample(clip, turned(phase, start) * clip.duration());
            if let Some(root) = &self.root {
                root.strip(target);
            }
            if !first {
                pose.blend(&self.scratch, share / sum);
            }
        }
    }

    pub fn advance(
        &mut self,
        skeleton: &Skeleton,
        clips: &[impl Footage],
        delta: f32,
        pose: &mut Pose,
        mut heard: impl FnMut(u32),
    ) -> Step {
        let state = &self.states[self.state];
        state.motion.shares(self.aim, &self.strides, &mut self.shares);
        let used = || self.shares.iter().filter(|(_, share)| *share > LEAST);
        let length: f32 = used().map(|(clip, share)| clips[*clip].duration() * share).sum();
        let (from, rate) = (self.phase, self.pace(state.speed / length.max(1e-4)));
        let to = from + delta * rate;
        let ended = !state.looped && !(0.0..1.0).contains(&to);
        self.phase = if state.looped {
            to.rem_euclid(1.0)
        } else {
            to.clamp(0.0, 1.0)
        };
        let mut step = Step {
            ended,
            ..Step::default()
        };
        if let Some(root) = &self.root {
            for (clip, share) in used() {
                let start = self.start_of(*clip);
                let clip = &clips[*clip];
                let ends = [from, self.phase].map(|phase| turned(phase, start) * clip.duration());
                let travel = if state.speed >= 0.0 {
                    root.between(clip, ends[0], ends[1])
                } else {
                    let forward = root.between(clip, ends[1], ends[0]);
                    Travel {
                        offset: Quat::from_rotation_y(-forward.yaw) * -forward.offset,
                        yaw: -forward.yaw,
                    }
                };
                step.offset += travel.offset * *share;
                step.yaw += travel.yaw * share;
            }
        }
        let main = used().max_by(|a, b| a.1.total_cmp(&b.1)).map(|(clip, _)| *clip);
        let (low, high) = (from.min(to), from.max(to));
        for cue in self.cues.iter().filter(|cue| Some(cue.clip) == main) {
            let at = cue.time / clips[cue.clip].duration().max(1e-4) - self.start_of(cue.clip);
            let next = if state.looped { at + (low - at).ceil() } else { at };
            let moved = state.looped || self.phase != from;
            let at_end = !state.looped && to >= 1.0 && next == high;
            if moved && next >= low && (next < high || at_end) {
                heard(cue.name);
            }
        }
        self.sample(skeleton, clips, self.phase, pose);
        if std::mem::take(&mut self.switched) {
            self.pick_up(skeleton, clips, rate, pose);
        }
        self.fade[0] += delta;
        self.settle(pose);
        std::mem::swap(&mut self.shown.before, &mut self.shown.pose);
        self.shown.pose.copy_from(pose);
        self.shown.delta = delta;
        self.shown.frames = (self.shown.frames + 1).min(2);
        step
    }

    fn pick_up(&mut self, skeleton: &Skeleton, clips: &[impl Footage], rate: f32, pose: &Pose) {
        let known = self.shown.frames;
        if known == 0 {
            self.fade[1] = 0.0;
            return;
        }
        let delta = self.shown.delta.max(1e-4);
        let mut ahead = std::mem::replace(&mut self.ahead, Pose::empty());
        let next = (self.phase + rate * delta).min(1.0);
        self.sample(skeleton, clips, next, &mut ahead);
        let fade = self.fade[1];
        for (index, carry) in self.carry.iter_mut().enumerate() {
            let (new, soon) = (&pose.joints[index], &ahead.joints[index]);
            let (old, older) = (&self.shown.pose.joints[index], &self.shown.before.joints[index]);
            let place = old.position - new.position;
            let turn = apart(new.rotation, old.rotation);
            let moves = if known > 1 { 1.0 / delta } else { 0.0 };
            let speed = (old.position - older.position) - (soon.position - new.position);
            let spin = apart(older.rotation, old.rotation) - apart(new.rotation, soon.rotation);
            carry.place = [place, damped(place, speed * moves, fade)];
            carry.turn = [turn, damped(turn, spin * moves, fade)];
        }
        self.ahead = ahead;
    }

    fn settle(&self, pose: &mut Pose) {
        let [passed, fade] = self.fade;
        if passed >= fade {
            return;
        }
        let [kept, moved] = decay(passed / fade, fade);
        for (joint, carry) in pose.joints.iter_mut().zip(&self.carry) {
            joint.position += carry.place[0] * kept + carry.place[1] * moved;
            let turn = carry.turn[0] * kept + carry.turn[1] * moved;
            joint.rotation = (Quat::from_scaled_axis(turn) * joint.rotation).normalize();
        }
    }
}

#[cfg(test)]
mod tests;
