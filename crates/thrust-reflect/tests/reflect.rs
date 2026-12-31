#![allow(clippy::unwrap_used)]

use serde_json::json;
use thrust_core::math::Vec3;
use thrust_ecs::{Component, Entity, Resource, World};
use thrust_reflect::{Reflect, Registry, reflect, short_name};

#[derive(Debug, PartialEq, Clone, Copy)]
enum Mood {
    Calm,
    Angry,
}
reflect!(
    enum Mood {
        Calm,
        Angry,
    }
);

#[derive(Debug, PartialEq)]
struct Body {
    position: Vec3,
    mass: f32,
    mood: Mood,
    target: Option<Entity>,
    notes: Vec<String>,
}
reflect!(struct Body { position, mass, mood, target, notes });
impl Component for Body {}

struct Pair {
    first: Body,
    second: u32,
}
reflect!(struct Pair { first, second });

struct Marker;
reflect!(struct Marker);
impl Component for Marker {}

struct Score(u32);
reflect!(struct Score(points));
impl Resource for Score {}

fn body() -> Body {
    Body {
        position: Vec3::new(0.1, -2.0, f32::NAN),
        mass: 0.3,
        mood: Mood::Angry,
        target: Entity::from_bits(1 << 32 | 4),
        notes: vec!["one".into()],
    }
}

#[test]
fn values_survive_json_and_bytes() {
    let original = body();
    let shown = original.show();
    assert_eq!(
        shown,
        json!({"position": [0.1, -2.0, "NaN"], "mass": 0.3, "mood": "Angry", "target": "4v0", "notes": ["one"]})
    );
    let parsed = Body::parse(&shown).unwrap();
    assert_eq!(parsed.show(), shown);
    assert_eq!(parsed.mass, 0.3);
    let mut bytes = Vec::new();
    original.encode(&mut bytes);
    let mut input = bytes.as_slice();
    assert_eq!(Body::decode(&mut input).unwrap().show(), shown);
    assert!(input.is_empty());
    for length in 0..bytes.len() {
        assert!(Body::decode(&mut &bytes[..length]).is_err());
    }
    assert_eq!(Mood::kind(), "Calm|Angry");
    assert_eq!(
        Body::kind(),
        "{position: Vec3, mass: f32, mood: Calm|Angry, target: entity or null, notes: [text]}"
    );
}

#[test]
fn paths_reach_single_values() {
    let body = body();
    assert_eq!(body.pick(&["position", "y"]), Some(json!(-2.0)));
    assert_eq!(body.pick(&["position", "0"]), Some(json!(0.1)));
    assert_eq!(body.pick(&["notes", "0"]), Some(json!("one")));
    assert_eq!(body.pick(&["position", "q"]), None);
    assert_eq!(body.pick(&["speed"]), None);
}

#[test]
fn a_failed_patch_changes_nothing() {
    let mut body = body();
    body.patch(&json!({"mass": 2, "mood": "Calm"})).unwrap();
    assert_eq!((body.mass, body.mood), (2.0, Mood::Calm));
    let code = |result: thrust_core::Result<()>| result.unwrap_err().code;
    assert_eq!(
        code(body.patch(&json!({"mass": 3, "mood": "Bored"}))),
        "reflect.mismatch"
    );
    assert_eq!(code(body.patch(&json!({"mess": 3}))), "reflect.unknown_field");
    assert_eq!(code(body.patch(&json!({"mass": "heavy"}))), "reflect.mismatch");
    assert_eq!(body.mass, 2.0);
    let mut outer = Pair {
        first: body,
        second: 5,
    };
    assert!(
        outer
            .patch(&json!({"first": {"mass": 7, "mood": "Bored"}}))
            .is_err()
    );
    assert_eq!(outer.first.mass, 2.0);
    outer.patch(&json!({"first": {"mass": 7}})).unwrap();
    assert_eq!((outer.first.mass, outer.second), (7.0, 5));
    assert_eq!(
        Body::parse(&json!({"mass": 1})).unwrap_err().code,
        "reflect.missing_field"
    );
    assert!(u8::parse(&json!(300)).is_err());
    assert!(u8::parse(&json!(-1)).is_err());
}

#[test]
fn the_registry_reads_and_changes_a_world() {
    let mut registry = Registry::default();
    registry
        .component::<Body>()
        .component::<Marker>()
        .resource::<Score>();
    let mut world = World::default();
    let entity = world.spawn(body()).unwrap();
    let body = registry.find_component("Body").unwrap();
    (body.patch)(&mut world, entity, &json!({"mass": 9})).unwrap();
    assert_eq!((body.pick)(&world, entity, &["mass"]), Some(json!(9.0)));
    let marker = registry.find_component("Marker").unwrap();
    (marker.patch)(&mut world, entity, &json!({})).unwrap();
    assert!((marker.has)(&world, entity));
    (marker.remove)(&mut world, entity).unwrap();
    assert!(!(marker.has)(&world, entity));
    let score = registry.find_resource("Score").unwrap();
    assert_eq!((score.pick)(&world, &[]), None);
    (score.patch)(&mut world, &json!(7)).unwrap();
    assert_eq!((score.pick)(&world, &[]), Some(json!(7)));
    let saved = world.save(registry.codecs()).unwrap();
    (body.remove)(&mut world, entity).unwrap();
    world.load(registry.codecs(), &saved).unwrap();
    assert_eq!((body.pick)(&world, entity, &["mass"]), Some(json!(9.0)));
    assert!(
        registry
            .find_component("Bodi")
            .err()
            .unwrap()
            .message
            .contains("Body")
    );
    assert_eq!(short_name("a::b::C<d::E>"), "C<d::E>");
}

#[test]
fn old_values_fit_a_changed_type() {
    struct Changed {
        mass: i32,
        mood: Mood,
        target: Option<Entity>,
        notes: Vec<u32>,
        position: Vec3,
        size: [f32; 2],
        name: String,
        body: Mood,
    }
    reflect!(struct Changed { mass, mood, target, notes, position, size, name, body });
    let mut old = body().show();
    old["mass"] = json!(3.7);
    let new = Changed::adapt(Some(&old)).unwrap();
    assert_eq!((new.mass, new.mood, new.target), (3, Mood::Angry, body().target));
    assert_eq!(
        (new.notes, new.name, new.body),
        (vec![0], String::new(), Mood::Calm)
    );
    assert_eq!((new.position.y, new.size), (-2.0, [0.0; 2]));
    assert_eq!(Entity::adapt(None).unwrap_err().code, "reflect.no_default");
}

#[test]
fn a_shape_sees_order_and_field_types() {
    mod first {
        pub struct Pair {
            pub a: f32,
            pub b: f32,
        }
        thrust_reflect::reflect!(struct Pair { a, b });
    }
    mod second {
        pub struct Pair {
            pub b: f32,
            pub a: f32,
        }
        thrust_reflect::reflect!(struct Pair { a, b });
    }
    assert_eq!(first::Pair::kind(), second::Pair::kind());
    assert_ne!(first::Pair::shape(), second::Pair::shape());
    assert_eq!(first::Pair::shape(), first::Pair::shape());
    assert_ne!(<Vec<first::Pair>>::shape(), <Vec<second::Pair>>::shape());
}

mod saved {
    use thrust_core::math::Vec3;
    use thrust_ecs::{Component, Entity, Resource};
    use thrust_reflect::reflect;

    #[derive(Clone, Copy, PartialEq, Debug)]
    pub enum Mood {
        Calm,
        Angry,
        Tired,
    }
    reflect!(
        enum Mood {
            Calm,
            Angry,
            Tired,
        }
    );

    pub mod old {
        use super::*;
        pub struct Marker;
        reflect!(struct Marker);
        pub struct Hero {
            pub health: u8,
            pub place: Vec3,
            pub moods: Vec<Mood>,
            pub friend: Option<Entity>,
            pub name: String,
            pub marks: [Marker; 2],
        }
        reflect!(struct Hero { health, place, moods, friend, name, marks });
        impl Component for Hero {}
        pub struct Day(pub u32);
        reflect!(struct Day(count));
        impl Resource for Day {}
    }

    pub mod new {
        use super::*;
        pub struct Hero {
            pub name: String,
            pub armour: f32,
            pub health: f32,
            pub friend: Option<Entity>,
            pub moods: Vec<Mood>,
            pub place: Vec3,
        }
        reflect!(struct Hero { name, armour, health, friend, moods, place });
        impl Component for Hero {}
        pub struct Day(pub f64);
        reflect!(struct Day(count));
        impl Resource for Day {}
    }
}

fn renamed(bytes: &[u8]) -> Vec<u8> {
    let (old, new) = (b"saved::old::", b"saved::new::");
    let mut bytes = bytes.to_vec();
    for start in 0..bytes.len() - old.len() {
        if bytes[start..].starts_with(old) {
            bytes[start..start + new.len()].copy_from_slice(new);
        }
    }
    bytes
}

#[test]
fn an_old_save_fits_changed_types() {
    let (mut before, mut after) = (Registry::default(), Registry::default());
    before
        .component::<saved::old::Hero>()
        .resource::<saved::old::Day>();
    after
        .component::<saved::new::Hero>()
        .resource::<saved::new::Day>();
    let mut world = World::default();
    world.insert_resource(saved::old::Day(12));
    let mut friend = None;
    for health in [70, 80] {
        let hero = saved::old::Hero {
            health,
            place: Vec3::new(1.0, 2.5, -3.0),
            moods: vec![saved::Mood::Tired, saved::Mood::Angry],
            friend,
            name: format!("hero {health}"),
            marks: [saved::old::Marker, saved::old::Marker],
        };
        friend = Some(world.spawn(hero).unwrap());
    }
    let bytes = renamed(&world.save(before.codecs()).unwrap());
    let mut world = World::default();
    world.load(after.codecs(), &bytes).unwrap();
    let hero = world.get::<saved::new::Hero>(friend.unwrap()).unwrap();
    assert_eq!(
        (hero.health, hero.armour, hero.name.as_str()),
        (80.0, 0.0, "hero 80")
    );
    assert_eq!(hero.moods, [saved::Mood::Tired, saved::Mood::Angry]);
    assert_eq!(hero.place, Vec3::new(1.0, 2.5, -3.0));
    assert_eq!(
        world
            .get::<saved::new::Hero>(hero.friend.unwrap())
            .unwrap()
            .health,
        70.0
    );
    assert_eq!(world.resource::<saved::new::Day>().unwrap().0, 12.0);
    for position in (4..bytes.len()).step_by(3) {
        let mut damaged = bytes.clone();
        damaged[position] ^= 0x5a;
        let _ = world.load(after.codecs(), &damaged);
        assert!(world.load(after.codecs(), &bytes[..position]).is_err());
    }
}
