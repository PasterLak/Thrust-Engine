mod sight;

pub use sight::Sight;

use crate::{Footage, PackedClip, Pose};
use thrust_asset::Skeleton;
use thrust_core::math::{Affine3A, Vec3};
use thrust_core::{Error, Result};

const KEEP_OWN: f32 = 0.8;
const LEAVE_OWN: f32 = 1.15;
const KEEP_GRADE: f32 = 1.05;

#[derive(Clone, Copy, Debug)]
pub struct Act {
    pub clip: usize,
    pub speed: f32,
}

#[derive(Clone, Debug)]
pub struct Grade<C = PackedClip> {
    pub skeleton: Skeleton,
    pub clips: Vec<C>,
    pub reach: f32,
    pub every: u32,
}

#[derive(Clone, Debug)]
pub struct TroupeDesc<C = PackedClip> {
    pub members: usize,
    pub own: usize,
    pub phases: usize,
    pub fade: f32,
    pub unseen: f32,
    pub radius: f32,
    pub acts: Vec<Act>,
    pub grades: Vec<Grade<C>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Job {
    pub guise: usize,
    pub fresh: bool,
    pub member: Option<usize>,
    grade: usize,
}

#[derive(Clone, Copy)]
struct Scene {
    act: usize,
    phase: usize,
}

#[derive(Clone, Copy)]
struct Own {
    guise: usize,
    fresh: bool,
    share: f32,
}

#[derive(Clone, Copy)]
struct Member {
    center: Vec3,
    act: usize,
    now: Scene,
    before: Scene,
    changed: f32,
    waited: f32,
    distance: f32,
    grade: usize,
    own: Option<Own>,
    guise: Option<usize>,
    present: bool,
    seen: bool,
    chosen: bool,
}

pub struct Troupe<C = PackedClip> {
    desc: TroupeDesc<C>,
    clocks: Vec<f32>,
    members: Vec<Member>,
    near: Vec<(f32, u32)>,
    free: Vec<usize>,
    worn: Vec<u32>,
    posed: Vec<u32>,
    jobs: Vec<Job>,
    poses: Vec<Pose>,
    spare: Pose,
    frame: u32,
}

fn smooth(share: f32) -> f32 {
    let share = share.clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

fn rate<C: Footage>(desc: &TroupeDesc<C>, act: usize) -> f32 {
    let act = desc.acts[act];
    act.speed / desc.grades[0].clips[act.clip].duration().max(1e-4)
}

impl<C: Footage> TroupeDesc<C> {
    fn check(&self) -> Result<()> {
        let bad = |text: &str| Err(Error::new("animation.troupe", text.to_owned()));
        if self.grades.len() < 2 || self.phases == 0 || self.acts.is_empty() {
            return bad("needs acts, phases, a grade for own poses and one for shared poses");
        }
        let clips = self.grades.iter().map(|grade| grade.clips.len()).min();
        if self.acts.iter().any(|act| Some(act.clip) >= clips) {
            return bad("an act names a clip that a grade does not have");
        }
        if !self.grades.is_sorted_by(|a, b| a.reach < b.reach) {
            return bad("each grade must reach further than the one before");
        }
        Ok(())
    }

    pub fn guises(&self, grade: usize) -> usize {
        if grade == 0 {
            self.own
        } else {
            self.phases * self.acts.len()
        }
    }
}

impl<C: Footage> Troupe<C> {
    pub fn new(desc: TroupeDesc<C>) -> Result<Self> {
        desc.check()?;
        let guises = (0..desc.grades.len()).map(|grade| desc.guises(grade)).sum();
        let still = Scene { act: 0, phase: 0 };
        let member = Member {
            center: Vec3::ZERO,
            act: 0,
            now: still,
            before: still,
            changed: desc.fade,
            waited: 0.0,
            distance: 0.0,
            grade: 1,
            own: None,
            guise: None,
            present: false,
            seen: false,
            chosen: false,
        };
        Ok(Self {
            clocks: vec![0.0; desc.acts.len()],
            members: vec![member; desc.members],
            near: Vec::with_capacity(desc.members),
            free: (0..desc.own).rev().collect(),
            worn: vec![0; guises],
            posed: vec![0; guises],
            jobs: Vec::with_capacity(guises),
            poses: desc
                .grades
                .iter()
                .map(|grade| Pose::rest(&grade.skeleton))
                .collect(),
            spare: Pose::rest(&desc.grades[0].skeleton),
            frame: 0,
            desc,
        })
    }

    pub fn desc(&self) -> &TroupeDesc<C> {
        &self.desc
    }

    pub fn enter(&mut self, member: usize, center: Vec3, act: usize, phase: f32) {
        self.leave(member);
        let now = Scene {
            act,
            phase: self.nearest(act, phase),
        };
        let member = &mut self.members[member];
        (member.center, member.act, member.now) = (center, act, now);
        (member.changed, member.waited) = (self.desc.fade, 0.0);
        (member.present, member.seen) = (true, false);
    }

    pub fn leave(&mut self, member: usize) {
        let member = &mut self.members[member];
        member.present = false;
        member.guise = None;
        if let Some(own) = member.own.take() {
            self.free.push(own.guise);
        }
    }

    pub fn place(&mut self, member: usize, center: Vec3) {
        self.members[member].center = center;
    }

    pub fn play(&mut self, member: usize, act: usize) {
        self.members[member].act = act.min(self.desc.acts.len() - 1);
    }

    pub fn phase(&self, member: usize) -> f32 {
        self.phase_of(self.members[member].now)
    }

    pub fn share(&self, member: usize) -> f32 {
        self.members[member].own.map_or(0.0, |own| smooth(own.share))
    }

    pub fn guise(&self, member: usize) -> Option<usize> {
        self.members[member].guise
    }

    pub fn jobs(&self) -> &[Job] {
        &self.jobs
    }

    fn phase_of(&self, scene: Scene) -> f32 {
        (self.clocks[scene.act] + scene.phase as f32 / self.desc.phases as f32).fract()
    }

    fn nearest(&self, act: usize, phase: f32) -> usize {
        let steps = (phase - self.clocks[act]) * self.desc.phases as f32;
        (steps.round() as i64).rem_euclid(self.desc.phases as i64) as usize
    }

    fn change(&mut self, index: usize) {
        let member = self.members[index];
        let phase = self.nearest(member.act, self.phase_of(member.now));
        let member = &mut self.members[index];
        member.before = member.now;
        member.now = Scene {
            act: member.act,
            phase,
        };
        member.waited = 0.0;
    }

    pub fn plan(&mut self, sight: &Sight, delta: f32) {
        self.frame += 1;
        for act in 0..self.clocks.len() {
            let moved = self.clocks[act] + delta * rate(&self.desc, act);
            self.clocks[act] = moved.rem_euclid(1.0);
        }
        self.near.clear();
        for index in 0..self.members.len() {
            if self.members[index].present {
                self.look(index, sight, delta);
            }
        }
        if self.near.len() > self.desc.own {
            let nearer = |a: &(f32, u32), b: &(f32, u32)| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1));
            self.near.select_nth_unstable_by(self.desc.own, nearer);
            self.near.truncate(self.desc.own);
        }
        for (_, index) in &self.near {
            self.members[*index as usize].chosen = true;
        }
        self.jobs.clear();
        for index in 0..self.members.len() {
            self.fade(index, delta);
        }
        for number in 0..self.near.len() {
            let index = self.near[number].1 as usize;
            if self.members[index].own.is_none()
                && let Some(guise) = self.free.pop()
            {
                let member = &mut self.members[index];
                member.own = Some(Own {
                    guise,
                    fresh: true,
                    share: if member.guise.is_none() { 1.0 } else { 0.0 },
                });
            }
        }
        for index in 0..self.members.len() {
            self.dress(index);
        }
        self.share_out();
    }

    fn look(&mut self, index: usize, sight: &Sight, delta: f32) {
        let fade = self.desc.fade;
        let member = &mut self.members[index];
        member.chosen = false;
        member.distance = member.center.distance(sight.eye);
        member.seen = sight.sees(member.center, self.desc.radius);
        member.changed = (member.changed + delta).min(fade);
        let changing = member.act != member.now.act;
        let member = *member;
        let busy = member.changed < fade;
        if changing && member.own.is_some() && member.seen {
            if !busy {
                self.change(index);
                self.members[index].changed = 0.0;
            }
        } else if changing {
            self.members[index].waited += delta;
            if !member.seen || self.members[index].waited > fade || self.desc.own == 0 {
                self.change(index);
            }
        }
        let grades = &self.desc.grades;
        let (keep, leave) = if member.own.is_some() {
            (KEEP_OWN, LEAVE_OWN)
        } else {
            (1.0, 1.0)
        };
        let close = member.distance < grades[0].reach * leave;
        let whole = member.distance < grades[grades.len() - 1].reach;
        if member.seen && (close || whole && (changing || busy)) {
            self.near.push((member.distance * keep, index as u32));
        }
    }

    fn fade(&mut self, index: usize, delta: f32) {
        let member = &mut self.members[index];
        let Some(own) = &mut member.own else {
            return;
        };
        let step = delta / self.desc.fade.max(1e-4);
        own.share = (own.share + if member.chosen { step } else { -step }).clamp(0.0, 1.0);
        let done = own.share == 0.0 && member.changed >= self.desc.fade && !member.chosen;
        if !member.seen || done {
            self.free.push(own.guise);
            member.own = None;
            member.changed = self.desc.fade;
        }
    }

    fn dress(&mut self, index: usize) {
        let grades = &self.desc.grades;
        let member = &mut self.members[index];
        member.guise = None;
        let last = grades.len() - 1;
        let reach = if member.seen {
            f32::INFINITY
        } else {
            self.desc.unseen
        };
        if !member.present {
            return;
        }
        while member.grade < last && member.distance > grades[member.grade].reach * KEEP_GRADE {
            member.grade += 1;
        }
        while member.grade > 1 && member.distance < grades[member.grade - 1].reach / KEEP_GRADE {
            member.grade -= 1;
        }
        if let Some(own) = &mut member.own {
            member.guise = Some(own.guise);
            self.jobs.push(Job {
                guise: own.guise,
                fresh: std::mem::take(&mut own.fresh),
                member: Some(index),
                grade: 0,
            });
        } else if member.distance <= grades[last].reach && member.distance <= reach {
            let shared = self.desc.phases * self.desc.acts.len();
            let first = self.desc.own + (member.grade - 1) * shared;
            let guise = first + member.now.act * self.desc.phases + member.now.phase;
            self.worn[guise] = self.frame;
            member.guise = Some(guise);
        }
    }

    fn share_out(&mut self) {
        let shared = self.desc.phases * self.desc.acts.len();
        for guise in self.desc.own..self.worn.len() {
            if self.worn[guise] != self.frame {
                continue;
            }
            let grade = 1 + (guise - self.desc.own) / shared;
            let every = self.desc.grades[grade].every.max(1);
            let age = self.frame - self.posed[guise];
            let fresh = self.posed[guise] == 0 || age > every;
            if fresh || (self.frame + guise as u32).is_multiple_of(every) {
                self.posed[guise] = self.frame;
                self.jobs.push(Job {
                    guise,
                    fresh,
                    member: None,
                    grade,
                });
            }
        }
    }

    fn sample(&mut self, grade: usize, scene: Scene) {
        let phase = self.phase_of(scene);
        let grade_desc = &self.desc.grades[grade];
        let clip = &grade_desc.clips[self.desc.acts[scene.act].clip];
        let pose = &mut self.poses[grade];
        pose.reset(&grade_desc.skeleton);
        pose.sample(clip, phase * clip.duration());
    }

    pub fn pose(
        &mut self,
        job: Job,
        bones: &mut [Affine3A],
        morphs: &mut [f32],
        live: impl FnOnce(usize, &mut Pose),
    ) {
        if let Some(index) = job.member {
            let member = self.members[index];
            self.sample(0, member.now);
            if member.changed < self.desc.fade {
                std::mem::swap(&mut self.spare, &mut self.poses[0]);
                self.sample(0, member.before);
                let share = smooth(member.changed / self.desc.fade);
                self.poses[0].blend(&self.spare, share);
            }
            let share = self.share(index);
            if share > 0.0 {
                self.spare.copy_from(&self.poses[0]);
                live(index, &mut self.poses[0]);
                self.poses[0].blend(&self.spare, 1.0 - share);
            }
        } else {
            let place = (job.guise - self.desc.own) % (self.desc.phases * self.desc.acts.len());
            let scene = Scene {
                act: place / self.desc.phases,
                phase: place % self.desc.phases,
            };
            self.sample(job.grade, scene);
        }
        let pose = &mut self.poses[job.grade];
        pose.matrices(&self.desc.grades[job.grade].skeleton, bones);
        morphs.copy_from_slice(&pose.morphs);
    }
}

#[cfg(test)]
mod tests;
