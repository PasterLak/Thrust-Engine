use super::*;
use crate::testing::person;
use std::f32::consts::TAU;
use thrust_asset::{Bind, Channel, Clip, Interpolation, Track};
use thrust_core::math::Quat;

const DELTA: f32 = 1.0 / 60.0;
const HEAD: usize = 9;
const ANKLE: usize = 3;
const BENT: f32 = 0.17;

fn stride(skeleton: &Skeleton, swing: f32, duration: f32) -> Clip {
    let times: Vec<f32> = (0..=24).map(|key| duration * key as f32 / 24.0).collect();
    let turn = |joint: usize| {
        let turn =
            move |time: &f32| Quat::from_rotation_x((time / duration * TAU + joint as f32).sin() * swing);
        Channel::Rotation(times.iter().map(turn).collect())
    };
    Clip {
        name: String::new(),
        duration,
        tracks: (0..skeleton.joints.len())
            .map(|joint| Track {
                joint,
                times: times.clone(),
                interpolation: Interpolation::Linear,
                channel: turn(joint),
            })
            .collect(),
    }
}

fn desc(members: usize, own: usize) -> TroupeDesc<Clip> {
    let mut skeleton = person();
    skeleton.binds = (0..skeleton.joints.len())
        .map(|joint| Bind {
            joint,
            inverse: Affine3A::IDENTITY,
        })
        .collect();
    let clips = vec![stride(&skeleton, 0.3, 1.0), stride(&skeleton, 0.5, 0.7)];
    let grade = |reach, every| Grade {
        skeleton: skeleton.clone(),
        clips: clips.clone(),
        reach,
        every,
    };
    TroupeDesc {
        members,
        own,
        phases: 16,
        fade: 0.3,
        unseen: 20.0,
        radius: 1.0,
        acts: vec![Act { clip: 0, speed: 1.0 }, Act { clip: 1, speed: 1.0 }],
        grades: vec![grade(10.0, 1), grade(40.0, 1), grade(100.0, 3)],
    }
}

fn fastest(desc: &TroupeDesc<Clip>, act: usize) -> f32 {
    let skeleton = &desc.grades[0].skeleton;
    let clip = &desc.grades[0].clips[act];
    let mut pose = Pose::rest(skeleton);
    let mut last: Option<[Vec3; 2]> = None;
    let mut fastest = 0.0f32;
    for frame in 0..200 {
        pose.sample_looped(clip, frame as f32 * DELTA);
        pose.place(skeleton);
        let now = [HEAD, ANKLE].map(|joint| pose.at(joint));
        let last = last.replace(now).unwrap_or(now);
        fastest = fastest
            .max(now[0].distance(last[0]))
            .max(now[1].distance(last[1]));
    }
    fastest
}

fn faded(gap: f32, desc: &TroupeDesc<Clip>) -> f32 {
    1.5 * gap * DELTA / desc.fade
}

struct Stage {
    troupe: Troupe<Clip>,
    guises: Vec<Vec<Affine3A>>,
    sight: Sight,
}

impl Stage {
    fn new(desc: TroupeDesc<Clip>) -> Self {
        let bones = desc.grades[0].skeleton.binds.len();
        let guises = (0..desc.grades.len()).map(|grade| desc.guises(grade)).sum();
        Self {
            guises: vec![vec![Affine3A::IDENTITY; bones]; guises],
            troupe: Troupe::new(desc).unwrap(),
            sight: Sight::new(Vec3::ZERO, Vec3::Z, 1.0, 1.5),
        }
    }

    fn step(&mut self) {
        self.troupe.plan(&self.sight, DELTA);
        for index in 0..self.troupe.jobs().len() {
            let job = self.troupe.jobs()[index];
            let bones = &mut self.guises[job.guise];
            self.troupe.pose(job, bones, &mut [], |_, pose| {
                pose.joints[HEAD].rotation *= Quat::from_rotation_y(1.0);
                pose.joints[7].rotation *= Quat::from_rotation_x(0.4);
            });
        }
    }

    fn joint(&self, member: usize, joint: usize) -> Vec3 {
        self.guises[self.troupe.guise(member).unwrap()][joint]
            .translation
            .into()
    }
}

#[test]
fn a_leaving_character_takes_a_shared_pose_without_a_jump() {
    let mut stage = Stage::new(desc(3, 2));
    stage.troupe.enter(0, Vec3::Z * 5.0, 0, 0.33);
    let (mut last, mut shared, mut greatest) = (None, 0, 0.0f32);
    for frame in 0..600 {
        let away = 5.0
            + if frame < 300 {
                frame as f32
            } else {
                600.0 - frame as f32
            } * 0.1;
        stage.troupe.place(0, Vec3::Z * away);
        stage.step();
        let own = stage.troupe.guise(0).unwrap() < 2;
        shared += usize::from(!own);
        let now = [HEAD, ANKLE].map(|joint| stage.joint(0, joint));
        if let Some(last) = last.replace(now) {
            let moved = now.iter().zip(last).map(|(now, last)| now.distance(last));
            greatest = moved.fold(greatest, f32::max);
        }
    }
    assert!((300..560).contains(&shared), "{shared}");
    let limit = fastest(stage.troupe.desc(), 0) + faded(BENT, stage.troupe.desc());
    assert!(greatest < limit, "{greatest} m in one frame, not {limit}");
}

#[test]
fn the_shared_pose_is_the_own_pose_at_the_same_moment() {
    let mut stage = Stage::new(desc(2, 1));
    stage.troupe.enter(0, Vec3::Z * 5.0, 0, 0.25);
    stage.troupe.enter(1, Vec3::Z * 30.0, 0, 0.25);
    for _ in 0..50 {
        stage.troupe.plan(&stage.sight, DELTA);
        for index in 0..stage.troupe.jobs().len() {
            let job = stage.troupe.jobs()[index];
            stage
                .troupe
                .pose(job, &mut stage.guises[job.guise], &mut [], |_, _| ());
        }
    }
    assert_ne!(stage.troupe.guise(0), stage.troupe.guise(1));
    assert_eq!(stage.joint(0, ANKLE), stage.joint(1, ANKLE));
}

#[test]
fn another_act_fades_in_even_far_away() {
    let mut stage = Stage::new(desc(1, 1));
    stage.troupe.enter(0, Vec3::Z * 25.0, 0, 0.0);
    stage.step();
    assert!(stage.troupe.guise(0).unwrap() >= 1);
    let (mut last, mut greatest, mut own) = (stage.joint(0, ANKLE), 0.0f32, 0);
    for frame in 0..120 {
        if frame == 20 {
            stage.troupe.play(0, 1);
        }
        stage.step();
        own += usize::from(stage.troupe.guise(0) == Some(0));
        let now = stage.joint(0, ANKLE);
        greatest = greatest.max(now.distance(last));
        last = now;
    }
    assert!((15..70).contains(&own), "{own}");
    let limit = fastest(stage.troupe.desc(), 1) + faded(0.55, stage.troupe.desc());
    assert!(greatest < limit, "{greatest} m in one frame, not {limit}");
    assert!(stage.troupe.guise(0).unwrap() > 16);
}

#[test]
fn own_poses_go_to_the_nearest_in_view() {
    let mut stage = Stage::new(desc(40, 4));
    for member in 0..40 {
        let side = if member % 2 == 0 { 1.0 } else { -1.0 };
        let place = Vec3::Z * side * (2.0 + member as f32 * 0.15);
        stage.troupe.enter(member, place, 0, member as f32 / 40.0);
    }
    for _ in 0..60 {
        stage.step();
    }
    let own: Vec<_> = (0..40)
        .filter(|member| stage.troupe.share(*member) > 0.0)
        .collect();
    assert_eq!(own, [0, 2, 4, 6]);
    assert!((0..40).all(|member| stage.troupe.guise(member).is_some()));
    assert!(stage.troupe.jobs().len() <= 4 + 16);
}

#[test]
fn nobody_in_a_guise_means_no_work() {
    let mut stage = Stage::new(desc(3, 2));
    stage.step();
    assert!(stage.troupe.jobs().is_empty());
    stage.troupe.enter(0, Vec3::Z * -30.0, 0, 0.0);
    stage.troupe.enter(1, Vec3::Z * 300.0, 0, 0.0);
    stage.troupe.enter(2, Vec3::Z * -15.0, 0, 0.0);
    stage.step();
    let worn = [0, 1, 2].map(|member| stage.troupe.guise(member).is_some());
    assert_eq!((worn, stage.troupe.jobs().len()), ([false, false, true], 1));
    stage.troupe.leave(2);
    stage.step();
    assert!(stage.troupe.jobs().is_empty());
}

#[test]
fn far_poses_rest_between_their_turns() {
    let mut stage = Stage::new(desc(1, 1));
    stage.troupe.enter(0, Vec3::Z * 60.0, 0, 0.0);
    stage.step();
    assert!(stage.troupe.jobs()[0].fresh);
    let mut jobs = 0;
    for _ in 0..30 {
        stage.step();
        jobs += stage.troupe.jobs().len();
        assert!(stage.troupe.jobs().iter().all(|job| !job.fresh));
    }
    assert_eq!(jobs, 10);
}

#[test]
fn a_troupe_needs_grades_that_reach_further() {
    let mut wrong = desc(1, 1);
    wrong.grades[1].reach = 5.0;
    assert!(Troupe::new(wrong).is_err());
    let mut wrong = desc(1, 1);
    wrong.acts[0].clip = 7;
    assert!(Troupe::new(wrong).is_err());
}

#[test]
#[ignore = "timing"]
fn cost_of_a_troupe() {
    for members in [1000, 5000] {
        let mut stage = Stage::new(desc(members, 32));
        for member in 0..members {
            let place = Vec3::new((member % 50) as f32 - 25.0, 0.0, (member / 50) as f32 + 2.0);
            stage
                .troupe
                .enter(member, place, member % 2, member as f32 * 0.37 % 1.0);
        }
        let start = std::time::Instant::now();
        for _ in 0..1000 {
            stage.step();
        }
        let time = start.elapsed().as_secs_f32();
        println!(
            "{members} members, {} poses: {time:.4} ms",
            stage.troupe.jobs().len()
        );
    }
}
