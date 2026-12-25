mod curve;
mod director;

use crate::{Footage, Pose};
use thrust_asset::Skeleton;
use thrust_core::math::{Affine3A, Mat3, Quat, Vec3};

pub use curve::{Curve, Ease, Key, Mixed};
pub use director::{Beat, Director};

#[derive(Clone, Debug)]
pub enum Aim {
    Toward(Curve<Vec3>),
    Turn(Curve<Quat>),
}

#[derive(Clone, Debug)]
pub struct Take {
    pub from: f32,
    pub blend: f32,
    pub eye: Curve<Vec3>,
    pub aim: Aim,
    pub roll: Curve<f32>,
    pub field: Curve<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lens {
    pub eye: Vec3,
    pub turn: Quat,
    pub field: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Play {
    pub actor: usize,
    pub clip: usize,
    pub from: f32,
    pub until: f32,
    pub start: f32,
    pub speed: f32,
    pub looped: bool,
    pub fade: f32,
}

#[derive(Clone, Debug)]
pub struct Path {
    pub actor: usize,
    pub place: Curve<Vec3>,
    pub turn: Curve<Quat>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub time: f32,
    pub name: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Noise {
    pub sound: usize,
    pub from: f32,
    pub seconds: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Timeline {
    pub seconds: f32,
    pub takes: Vec<Take>,
    pub plays: Vec<Play>,
    pub paths: Vec<Path>,
    pub noises: Vec<Noise>,
    pub marks: Vec<Mark>,
    pub values: Vec<Curve<f32>>,
}

fn eased(share: f32) -> f32 {
    let share = share.clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

impl Take {
    pub fn cut(from: f32, eye: Curve<Vec3>, aim: Aim) -> Self {
        Self {
            from,
            blend: 0.0,
            eye,
            aim,
            roll: Curve::still(0.0),
            field: Curve::still(0.9),
        }
    }

    fn lens(&self, time: f32) -> Lens {
        let time = time - self.from;
        let eye = self.eye.at(time);
        let turn = match &self.aim {
            Aim::Turn(turn) => turn.at(time),
            Aim::Toward(goal) => {
                let ahead = (goal.at(time) - eye).normalize_or(Vec3::NEG_Z);
                let up = if ahead.y.abs() > 0.999 { Vec3::Z } else { Vec3::Y };
                let right = ahead.cross(up).normalize();
                Quat::from_mat3(&Mat3::from_cols(right, right.cross(ahead), -ahead))
            }
        };
        Lens {
            eye,
            turn: turn * Quat::from_rotation_z(self.roll.at(time)),
            field: self.field.at(time),
        }
    }
}

impl Play {
    pub fn whole(actor: usize, clip: usize, from: f32, until: f32) -> Self {
        Self {
            actor,
            clip,
            from,
            until,
            start: 0.0,
            speed: 1.0,
            looped: true,
            fade: 0.25,
        }
    }

    fn weight(&self, time: f32) -> f32 {
        if time < self.from || time >= self.until {
            0.0
        } else if self.fade <= 0.0 {
            1.0
        } else {
            eased((time - self.from) / self.fade)
        }
    }
}

impl Timeline {
    pub fn lens(&self, time: f32) -> Option<Lens> {
        let mut shown: Option<Lens> = None;
        for take in self.takes.iter().filter(|take| take.from <= time) {
            let lens = take.lens(time);
            shown = Some(match shown {
                Some(before) if time < take.from + take.blend => {
                    let share = eased((time - take.from) / take.blend);
                    Lens {
                        eye: before.eye.lerp(lens.eye, share),
                        turn: before.turn.slerp(lens.turn, share),
                        field: before.field + (lens.field - before.field) * share,
                    }
                }
                _ => lens,
            });
        }
        shown
    }

    pub fn place(&self, actor: usize, time: f32) -> Option<Affine3A> {
        let path = self.paths.iter().find(|path| path.actor == actor)?;
        Some(Affine3A::from_rotation_translation(
            path.turn.at(time),
            path.place.at(time),
        ))
    }

    pub fn value(&self, value: usize, time: f32) -> f32 {
        self.values[value].at(time)
    }

    pub fn act(
        &self,
        actor: usize,
        time: f32,
        skeleton: &Skeleton,
        clips: &[impl Footage],
        [pose, scratch]: [&mut Pose; 2],
    ) -> bool {
        let mut acts = false;
        for play in self.plays.iter().filter(|play| play.actor == actor) {
            let weight = play.weight(time);
            if weight <= 0.0 {
                continue;
            }
            let clip = &clips[play.clip];
            let target = if acts { &mut *scratch } else { &mut *pose };
            let moment = play.start + (time - play.from) * play.speed;
            target.reset(skeleton);
            if play.looped {
                target.sample_looped(clip, moment);
            } else {
                target.sample(clip, moment.clamp(0.0, clip.duration()));
            }
            if acts {
                pose.blend(scratch, weight);
            }
            acts = true;
        }
        acts
    }
}

#[cfg(test)]
mod tests;
