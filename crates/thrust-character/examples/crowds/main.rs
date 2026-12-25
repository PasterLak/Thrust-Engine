#![allow(unsafe_code)]

mod stage;
mod town;

use stage::{Drawn, FIELD, Parts, SIZE, Stage, Traced, failed, view};
use std::alloc::{GlobalAlloc, Layout, System};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;
use thrust_animation::{Footage, Gaze, Player, Pose, Sight, State, Troupe, joint_named};
use thrust_asset::{Channel, Clip, Skeleton, Track};
use thrust_character::Mannequin;
use thrust_core::math::{Affine3A, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_scene::View;
use town::{Body, Walker, bodies, half, scene, troupe, walkers};

const DELTA: f32 = 1.0 / 60.0;
const WARM: usize = 60;
const FRAMES: usize = 180;

struct Counting;

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) };
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

struct Crowd {
    troupe: Troupe,
    walkers: Vec<Walker>,
    gaze: Gaze,
    skeleton: Skeleton,
    half: f32,
}

struct Alone {
    players: Vec<Player>,
    walkers: Vec<Walker>,
    pose: Pose,
    half: f32,
}

struct Timing {
    own: Vec<f32>,
    render: Vec<f32>,
    gpu: Vec<f32>,
    parts: Parts,
    shown: Parts,
    poses: usize,
    allocations: usize,
}

fn asked(name: &str) -> bool {
    std::env::args().any(|argument| argument == name)
}

impl Crowd {
    fn new(bodies: &[Body], walkers: Vec<Walker>, half: f32, skeleton: &Skeleton) -> Result<Self> {
        let joint = |name| joint_named(skeleton, name).ok_or_else(|| failed(name));
        let joints = [
            (joint("chest")?, 0.3),
            (joint("neck")?, 0.7),
            (joint("head")?, 1.0),
        ];
        let mut troupe = Troupe::new(troupe(bodies, walkers.len()))?;
        for (member, walker) in walkers.iter().enumerate() {
            troupe.enter(member, walker.center(), walker.act, walker.phase);
        }
        Ok(Self {
            troupe,
            walkers,
            gaze: Gaze::new(skeleton, &joints, Vec3::Z).ok_or_else(|| failed("gaze"))?,
            skeleton: skeleton.clone(),
            half,
        })
    }

    fn step(&mut self, stage: &mut dyn Stage, eye: Vec3, target: Vec3, delta: f32) -> usize {
        for (member, walker) in self.walkers.iter_mut().enumerate() {
            walker.step(self.half, delta);
            self.troupe.place(member, walker.center());
        }
        let sight = Sight::new(eye, target - eye, FIELD, SIZE[0] as f32 / SIZE[1] as f32);
        self.troupe.plan(&sight, delta);
        let (gaze, skeleton, walkers) = (&self.gaze, &self.skeleton, &self.walkers);
        for index in 0..self.troupe.jobs().len() {
            let job = self.troupe.jobs()[index];
            stage.guise(job.guise, job.fresh, &mut |bones, morphs| {
                self.troupe.pose(job, bones, morphs, |member, pose| {
                    let near = walkers[member].matrix().inverse().transform_point3(eye);
                    if near.z > 0.0 && near.length() < 7.0 {
                        pose.look(skeleton, gaze, near, 1.0);
                    }
                });
            });
        }
        for (member, walker) in self.walkers.iter().enumerate() {
            stage.wear(member, self.troupe.guise(member), &walker.matrix());
        }
        self.troupe.jobs().len()
    }
}

impl Alone {
    fn new(walkers: Vec<Walker>, half: f32, skeleton: &Skeleton) -> Self {
        let state = |clip| State {
            motion: thrust_animation::Motion::Clip(clip),
            speed: 1.0,
            looped: true,
        };
        let player = |walker: &Walker| {
            let mut player = Player::new(skeleton, (0..3).map(state).collect(), Vec::new(), None);
            player.start(walker.act, 0.0, walker.phase);
            player
        };
        Self {
            players: walkers.iter().map(player).collect(),
            walkers,
            pose: Pose::rest(skeleton),
            half,
        }
    }

    fn step(&mut self, stage: &mut dyn Stage, skeleton: &Skeleton, clips: &[Clip]) {
        for (member, walker) in self.walkers.iter_mut().enumerate() {
            walker.step(self.half, DELTA);
            self.players[member].advance(skeleton, clips, DELTA, &mut self.pose, |_| ());
            stage.actor(member, walker.matrix(), &mut |bones| {
                self.pose.matrices(skeleton, bones);
            });
        }
    }
}

impl Timing {
    fn new() -> Self {
        let room = || Vec::with_capacity(FRAMES);
        Self {
            own: room(),
            render: room(),
            gpu: room(),
            parts: Vec::with_capacity(256),
            shown: Vec::with_capacity(256),
            poses: 0,
            allocations: ALLOCATIONS.load(Ordering::Relaxed),
        }
    }

    fn stop(&mut self) {
        self.allocations = ALLOCATIONS.load(Ordering::Relaxed) - self.allocations;
    }

    fn start(&mut self) {
        self.allocations = ALLOCATIONS.load(Ordering::Relaxed);
    }

    fn add(&mut self, own: f32, render: f32, cost: &stage::Cost) {
        self.own.push(own);
        self.render.push(render - cost.waited);
        self.gpu.push(cost.gpu);
        for (name, time) in &self.shown {
            match self.parts.iter_mut().find(|(other, _)| other == name) {
                Some((_, sum)) => *sum += time,
                None => self.parts.push((name, *time)),
            }
        }
    }

    fn report(&mut self, label: &str, megabytes: f32) {
        let allocations = self.allocations;
        let middle = |values: &mut Vec<f32>| {
            values.sort_unstable_by(f32::total_cmp);
            values.get(values.len() / 2).copied().unwrap_or(0.0)
        };
        let (own, render) = (middle(&mut self.own), middle(&mut self.render));
        let gpu = middle(&mut self.gpu);
        println!(
            "{label}: animation {own:.3} ms, renderer cpu {render:.3} ms, gpu {gpu:.2} ms, {megabytes:.0} MB, {} poses in the last frame, {allocations} allocations in {FRAMES} frames",
            self.poses
        );
        let frames = self.gpu.len().max(1) as f32;
        let named = ["skin", "skin_refit", "skin_rebuild", "tlas"];
        let shown = self.parts.iter().filter(|(name, _)| named.contains(name));
        let shown: Vec<_> = shown
            .map(|(name, sum)| format!("{name} {:.3}", sum / frames))
            .collect();
        if !shown.is_empty() {
            println!("  {}", shown.join(", "));
        }
    }
}

fn since(start: Instant) -> f32 {
    start.elapsed().as_secs_f32() * 1000.0
}

fn bytes(clip: &Clip) -> usize {
    let track = |track: &Track| {
        let values = match &track.channel {
            Channel::Position(values) | Channel::Scale(values) => size_of_val(&values[..]),
            Channel::Rotation(values) => size_of_val(&values[..]),
            Channel::Morphs { values, .. } => size_of_val(&values[..]),
        };
        size_of::<Track>() + size_of_val(&track.times[..]) + values
    };
    clip.tracks.iter().map(track).sum()
}

fn describe(bodies: &[Body], clips: &[Clip]) {
    let raw: usize = clips.iter().map(bytes).sum();
    println!("clips before packing: {raw} bytes");
    for (level, body) in bodies.iter().enumerate() {
        let triangles: usize = body.parts.iter().map(|part| part.mesh.triangle_count()).sum();
        let error = body
            .grade
            .clips
            .iter()
            .map(|clip| clip.error())
            .fold(0.0, f32::max);
        println!(
            "grade {level}: {triangles} triangles, {} bones, clips {} bytes with {:.1} mm of error, up to {} m",
            body.grade.skeleton.binds.len(),
            body.grade.clips.iter().map(|clip| clip.bytes()).sum::<usize>(),
            error * 1000.0,
            body.grade.reach
        );
    }
}

fn crowd(
    stage: &mut dyn Stage,
    bodies: &[Body],
    mannequin: &Mannequin,
    members: usize,
    name: Option<&str>,
) -> Result<()> {
    let half = half(members);
    let mut crowd = Crowd::new(bodies, walkers(members), half, &mannequin.skeleton)?;
    stage.load(&scene(bodies, crowd.troupe.desc(), 0))?;
    let (eye, target) = (vec3(0.0, 2.6, -half - 3.0), vec3(0.0, 0.4, 6.0 - half));
    let mut timing = Timing::new();
    for frame in 0..WARM + FRAMES {
        let start = Instant::now();
        timing.poses = crowd.step(stage, eye, target, DELTA);
        let own = since(start);
        let start = Instant::now();
        let time = frame as f32 * DELTA;
        let cost = stage.draw(&view(eye, target, time, DELTA, frame == 0), &mut timing.shown)?;
        if frame + 1 == WARM {
            timing.start();
        }
        if frame >= WARM {
            timing.add(own, since(start), &cost);
        }
    }
    timing.stop();
    timing.report(&format!("{members} characters of a troupe"), stage.megabytes());
    if let Some(name) = name {
        let time = (WARM + FRAMES) as f32 * DELTA;
        stage.picture(
            &view(eye, target, time, DELTA, false),
            &format!("{name}-{members}"),
        )?;
    }
    Ok(())
}

fn alone(
    stage: &mut dyn Stage,
    bodies: &[Body],
    mannequin: &Mannequin,
    clips: &[Clip],
    members: usize,
) -> Result<()> {
    let half = half(members);
    let mut alone = Alone::new(walkers(members), half, &mannequin.skeleton);
    stage.load(&scene(bodies, &troupe(bodies, 0), members))?;
    let (eye, target) = (vec3(0.0, 2.6, -half - 3.0), vec3(0.0, 0.4, 6.0 - half));
    let mut timing = Timing::new();
    for frame in 0..WARM + FRAMES {
        let start = Instant::now();
        alone.step(stage, &mannequin.skeleton, clips);
        let own = since(start);
        let start = Instant::now();
        let time = frame as f32 * DELTA;
        let cost = stage.draw(&view(eye, target, time, DELTA, frame == 0), &mut timing.shown)?;
        if frame + 1 == WARM {
            timing.start();
        }
        if frame >= WARM {
            timing.add(own, since(start), &cost);
        }
    }
    timing.stop();
    timing.poses = members;
    timing.report(&format!("{members} characters on their own"), stage.megabytes());
    Ok(())
}

fn apart(a: &[u8], b: &[u8], away: f32) -> (usize, u8) {
    let [width, height] = SIZE.map(|side| side as usize);
    let reach = (1.2 / (away * (FIELD * 0.5).tan()) * height as f32 * 0.5) as usize;
    let inside = |pixel: &usize| {
        let (x, y) = (pixel % width, pixel / width);
        x.abs_diff(width / 2) < reach && y.abs_diff(height / 2) < reach
    };
    let gap = |pixel: usize| {
        let parts = pixel * 4..pixel * 4 + 3;
        parts.map(|part| a[part].abs_diff(b[part])).max().unwrap_or(0)
    };
    let gaps = (0..width * height).filter(inside).map(gap);
    gaps.fold((0, 0), |(count, most), gap| {
        (count + usize::from(gap > 24), most.max(gap))
    })
}

fn portrait(stage: &mut dyn Stage, bodies: &[Body], grade: usize, reach: f32, late: f32) -> Result<View> {
    let away = bodies[grade].grade.reach;
    let mut desc = troupe(bodies, 1);
    let room = troupe(bodies, 1);
    desc.phases = 960;
    desc.grades[grade].reach = away * reach;
    desc.own = usize::from(grade == 0);
    let shared = desc.phases * desc.acts.len();
    let late = late / bodies[0].grade.clips[1].duration();
    let mut troupe = Troupe::new(desc)?;
    troupe.enter(0, Vec3::Y * 0.9, 1, 0.25 + late);
    stage.load(&scene(bodies, &room, 0))?;
    let (eye, target) = (vec3(away, 1.6, 0.0), vec3(0.0, 0.9, 0.0));
    troupe.plan(&Sight::new(eye, target - eye, FIELD, 1.7), 0.0);
    let job = troupe.jobs()[0];
    let slot = match job.member {
        Some(_) => 0,
        None => room.own + (job.guise - troupe.desc().own) / shared * room.phases * room.acts.len(),
    };
    stage.guise(slot, true, &mut |bones, morphs| {
        troupe.pose(job, bones, morphs, |_, _| ());
    });
    stage.wear(0, Some(slot), &Affine3A::IDENTITY);
    Ok(view(eye, target, 1.0, DELTA, false))
}

fn switches(stage: &mut dyn Stage, bodies: &[Body], name: &str) -> Result<()> {
    for grade in 0..bodies.len() - 1 {
        let mut pictures = Vec::new();
        let views = [
            ("near", 1.1, 0.0),
            ("far", 0.9, 0.0),
            ("moved", 1.1, DELTA),
            ("again", 1.1, 0.0),
        ];
        for (label, reach, late) in views {
            let view = portrait(stage, bodies, grade, reach, late)?;
            for frame in 0..40 {
                let view = View {
                    reset: frame == 0,
                    ..view
                };
                stage.draw(&view, &mut Vec::new())?;
            }
            pictures.push(stage.picture(&view, &format!("{name}-switch-{grade}-{label}"))?);
        }
        let away = bodies[grade].grade.reach;
        let [(count, most), (moved, _), (noise, _)] =
            [1, 2, 3].map(|other| apart(&pictures[0], &pictures[other], away));
        println!(
            "grade {grade} to {} at {away} m: {count} pixels of the body differ by more than 24 of 255, at most by {most}; one frame of walking changes {moved}, noise alone {noise}",
            grade + 1
        );
    }
    Ok(())
}

fn run(stage: &mut dyn Stage, name: &str) -> Result<()> {
    let mannequin = Mannequin::new();
    let clips = mannequin.clips()?;
    let start = Instant::now();
    let bodies = bodies(&mannequin, &clips)?;
    println!("grades made in {:.0} ms", since(start));
    describe(&bodies, &clips);
    println!("memory without a scene: {:.0} MB", stage.megabytes());
    let measured = asked("--measure");
    if asked("--alone") {
        return alone(stage, &bodies, &mannequin, &clips, 1000);
    }
    if !measured {
        switches(stage, &bodies, name)?;
    }
    for members in [1000, 5000] {
        crowd(stage, &bodies, &mannequin, members, (!measured).then_some(name))?;
    }
    Ok(())
}

fn folder() -> Result<PathBuf> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.cache/crowds");
    std::fs::create_dir_all(&folder).map_err(Error::wrap("example.cache", folder.display()))?;
    Ok(folder)
}

fn main() -> Result<()> {
    let folder = folder()?;
    let checked = asked("--validation");
    let (mut stage, name): (Box<dyn Stage>, _) = if asked("--gl") {
        (Box::new(Drawn::new(&folder, checked)?), "gl")
    } else {
        (Box::new(Traced::new(&folder, checked)?), "traced")
    };
    run(&mut *stage, name)?;
    let problems = stage.problems()?;
    println!("validation messages: {problems}");
    if problems > 0 {
        return Err(failed("the driver reported problems"));
    }
    Ok(())
}
