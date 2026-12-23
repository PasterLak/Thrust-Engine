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
    assert_eq!(body.mass, 2.0);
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
