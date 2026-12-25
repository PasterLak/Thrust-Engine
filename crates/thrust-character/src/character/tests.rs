use super::*;
use thrust_reflect::Reflect;

const FRAME: f32 = 1.0 / 60.0;

struct Try {
    character: Character,
    contact: Contact,
    steps: Vec<u32>,
    last: Outcome,
    ground: fn(Vec3) -> f32,
}

impl Try {
    fn new(ground: fn(Vec3) -> f32) -> Self {
        let mannequin = Mannequin::without_meshes();
        Self {
            character: Character::new(&mannequin, Settings::default()).unwrap(),
            contact: Contact {
                grounded: true,
                ..Contact::default()
            },
            steps: Vec::new(),
            last: Outcome::default(),
            ground,
        }
    }

    fn step(&mut self, input: Input) {
        let floor = self.ground;
        let mut around = Around {
            ground: &mut |place| {
                Some(Ground {
                    height: floor(place),
                    normal: Vec3::Y,
                })
            },
            free_way: &mut |_, _| 1.0,
        };
        let steps = &mut self.steps;
        self.last = self
            .character
            .step(&input, &self.contact, FRAME, &mut around, |step| steps.push(step));
        self.contact.velocity = self.last.velocity;
        self.contact.feet += self.last.velocity * FRAME;
        let height = floor(self.contact.feet);
        self.contact.grounded = self.contact.feet.y <= height + 1e-3;
        self.contact.feet.y = self.contact.feet.y.max(height);
    }

    fn ankles(&self) -> [Vec3; 2] {
        let legs = &self.character.body.legs;
        [0, 1].map(|side| self.character.joint(legs[side].joints()[2]).translation.into())
    }
}

fn walk(x: f32, y: f32) -> Input {
    Input {
        walk: vec2(x, y),
        ..Input::default()
    }
}

#[test]
fn feet_stay_where_they_stand_while_walking_and_running() {
    for run in [false, true] {
        let mut test = Try::new(|_| 0.0);
        let input = Input {
            run,
            ..walk(0.0, 1.0)
        };
        (0..90).for_each(|_| test.step(input));
        let speed = if run { RUN.speed } else { WALK.speed };
        assert!((test.last.velocity.z - speed).abs() < 0.05);
        let (mut slid, mut stood) = (0.0f32, 0);
        for _ in 0..120 {
            let before = test.ankles();
            test.step(input);
            for (before, after) in before.into_iter().zip(test.ankles()) {
                if before.y < 0.0935 && after.y < 0.0935 {
                    slid = slid.max((after.z - before.z).abs() / FRAME / speed);
                    stood += 1;
                }
            }
        }
        assert!(stood > 20, "{stood}");
        assert!(slid < 0.4, "{slid}");
        assert!(test.steps.len() >= 6, "{:?}", test.steps);
        assert!(test.steps.windows(2).all(|pair| pair[0] != pair[1]));
    }
}

fn slip(speed: f32, holds: bool) -> f32 {
    let mut test = Try::new(|_| 0.0);
    test.character.settings.walk = speed;
    if !holds {
        test.character.grip.farthest = 0.0;
    }
    (0..90).for_each(|_| test.step(walk(0.0, 1.0)));
    let (mut slid, mut stood) = (0.0, 0.0f32);
    for _ in 0..240 {
        let (before, down) = (test.ankles(), test.character.player.planted());
        test.step(walk(0.0, 1.0));
        let after = test.ankles();
        let still = test.character.player.planted();
        for foot in (0..2).filter(|foot| down[*foot] >= 0.5 && still[*foot] >= 0.5) {
            slid += (after[foot].z - before[foot].z).abs() / FRAME / speed;
            stood += 1.0;
        }
    }
    slid / stood.max(1.0)
}

#[test]
fn feet_hold_at_every_speed_between_walk_and_run() {
    for speed in [1.0, WALK.speed, 2.0, 2.8, 3.5, RUN.speed] {
        let [free, held] = [false, true].map(|holds| slip(speed, holds));
        assert!(held < 0.03, "{speed} m/s: {free} free, {held} held");
    }
}

#[test]
fn right_is_right_of_the_view() {
    let mut test = Try::new(|_| 0.0);
    (0..60).for_each(|_| test.step(walk(1.0, 0.0)));
    let right = test.last.forward.cross(Vec3::Y).normalize();
    assert!(test.contact.feet.normalize().dot(right) > 0.99);
    assert!(test.last.eye.y > 1.2 && test.last.eye.distance(test.contact.feet) > 2.0);
}

#[test]
fn a_jump_leaves_the_ground_and_lands_with_bent_knees() {
    let mut test = Try::new(|_| 0.0);
    (0..30).for_each(|_| test.step(walk(0.0, 0.0)));
    test.step(Input {
        jump: true,
        ..Input::default()
    });
    assert!(test.last.jumped);
    let (mut highest, mut lowest, mut landed) = (0.0f32, 2.0f32, None);
    for _ in 0..90 {
        test.step(walk(0.0, 0.0));
        highest = highest.max(test.contact.feet.y);
        landed = landed.or(test.last.landed);
        let hips = test.character.joint(0).translation.y;
        lowest = lowest.min(hips - test.contact.feet.y);
    }
    assert!((0.6..1.0).contains(&highest), "{highest}");
    assert!(
        landed.is_some_and(|speed| (3.5..5.5).contains(&speed)),
        "{landed:?}"
    );
    assert!((0.7..0.92).contains(&lowest), "{lowest}");
}

#[test]
fn memory_brings_the_same_pose_back() {
    let mut test = Try::new(|place| if place.z > 1.0 { 0.15 } else { 0.0 });
    (0..75).for_each(|_| test.step(walk(0.3, 1.0)));
    let memory = Memory::parse(&test.character.memory.show()).unwrap();
    assert_eq!(memory, test.character.memory);
    let contact = test.contact;
    let mut ends = Vec::new();
    for _ in 0..2 {
        test.character.restore(memory.clone());
        test.contact = contact;
        (0..40).for_each(|_| test.step(walk(0.0, 1.0)));
        ends.push(test.character.matrices().to_vec());
    }
    for (one, other) in ends[0].iter().zip(&ends[1]) {
        assert!(one.abs_diff_eq(*other, 1e-4));
    }
}

#[test]
fn a_lying_character_gets_up() {
    let mut test = Try::new(|_| 0.0);
    (0..30).for_each(|_| test.step(walk(0.0, 1.0)));
    test.character.fall();
    let flat = Quat::from_rotation_x(1.5);
    let [now, _] = test.character.places();
    let base = test.contact.feet;
    let places: Vec<_> = now
        .iter()
        .map(|place| (flat * place.0, base + Vec3::Y * 0.12 + flat * (place.1 - base)))
        .collect();
    let mut around = Around {
        ground: &mut |_| Some(Ground::LEVEL),
        free_way: &mut |_, _| 1.0,
    };
    test.character.lie(&Input::default(), &places, FRAME, &mut around);
    let [now, _] = test.character.places();
    assert!(
        now.iter()
            .zip(&places)
            .all(|(one, other)| one.1.distance(other.1) < 1e-3)
    );
    let hips = places[0].1;
    test.contact.feet = vec3(hips.x, 0.0, hips.z);
    test.character.rise(test.contact.feet);
    test.step(walk(0.0, 0.0));
    assert!(test.character.joint(0).translation.y < 0.3);
    (0..90).for_each(|_| test.step(walk(0.0, 0.0)));
    assert!((test.character.joint(0).translation.y - 0.95).abs() < 0.03);
}

#[test]
fn a_wish_becomes_input_that_leads_there_from_any_view() {
    for (view, wish) in [
        (0.0, vec3(1.0, 0.0, 0.5)),
        (2.0, vec3(-0.6, 0.0, 0.9)),
        (-1.0, vec3(0.0, 0.0, 3.0)),
    ] {
        let mut test = Try::new(|_| 0.0);
        test.character.memory.look.x = view;
        let input = Input::toward(wish, view, &test.character.settings);
        (0..120).for_each(|_| test.step(input));
        let velocity = test.last.velocity;
        assert!(
            vec2(velocity.x - wish.x, velocity.z - wish.z).length() < 0.03,
            "{velocity} {wish}"
        );
    }
}

#[test]
fn a_walk_around_a_small_planet_is_a_walk_on_level_ground() {
    const RADIUS: f32 = 20.0;
    let mut level = Try::new(|_| 0.0);
    let mut round = Try::new(|_| 0.0);
    let frames = (RADIUS * std::f32::consts::TAU / WALK.speed / FRAME) as usize;
    round.contact.feet = Vec3::Y * RADIUS;
    let mut around = Around {
        ground: &mut |place: Vec3| {
            Some(Ground {
                height: RADIUS,
                normal: place.normalize(),
            })
        },
        free_way: &mut |_, _| 1.0,
    };
    let (mut far, mut lowest) = (0.0f32, RADIUS);
    for _ in 0..frames + 60 {
        level.step(walk(0.0, 1.0));
        let character = &mut round.character;
        character.stand_along(round.contact.feet);
        let out = character.step(&walk(0.0, 1.0), &round.contact, FRAME, &mut around, |_| {});
        let up = character.up();
        assert!(up.dot(round.contact.feet.normalize()) > 0.9999);
        let side = out.forward.cross(Vec3::Y).normalize_or(Vec3::X);
        let right = side * out.roll.cos() + side.cross(out.forward) * out.roll.sin();
        assert!(right.dot(up).abs() < 1e-3 && right.cross(out.forward).dot(up) > 0.0);
        assert!((out.eye - round.contact.feet).dot(up) > 0.8);
        assert!((character.place().transform_vector3(Vec3::Y) - up).length() < 1e-4);
        let head = character.joint(character.body.head).translation;
        far = far.max(
            (head.length() - RADIUS - level.character.joint(level.character.body.head).translation.y).abs(),
        );
        round.contact.velocity = out.velocity;
        round.contact.feet = (round.contact.feet + out.velocity * FRAME).normalize() * RADIUS;
        lowest = lowest.min(round.contact.feet.y);
    }
    assert!(far < 0.05, "{far}");
    assert!(lowest < -RADIUS * 0.999, "{lowest}");
}

#[test]
fn a_leaning_character_falls_and_gets_up() {
    let mut test = Try::new(|_| 0.0);
    let up = vec3(0.6, -0.3, 0.5).normalize();
    test.character.stand_along(up);
    let feet = up * 3.0;
    let mut around = Around {
        ground: &mut |_| None,
        free_way: &mut |_, _| 1.0,
    };
    let contact = Contact {
        feet,
        grounded: true,
        ..Contact::default()
    };
    test.character
        .step(&Input::default(), &contact, FRAME, &mut around, |_| {});
    let places = test.character.places()[0].to_vec();
    test.character.fall();
    test.character.lie(&Input::default(), &places, FRAME, &mut around);
    for (before, after) in places.iter().zip(test.character.places()[0]) {
        assert!(before.1.distance(after.1) < 1e-3);
        assert!(before.0.dot(after.0).abs() > 0.9999);
    }
    test.character.rise(feet);
    let hips = test.character.body.hips;
    let risen = Vec3::from(test.character.joint(hips).translation);
    assert!(risen.distance(feet) < 1.3, "{risen}");
}
