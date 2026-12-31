#![allow(clippy::unwrap_used)]
mod fake;

use fake::Fake;
use std::f32::consts::FRAC_PI_2;
use thrust_core::math::{I64Vec3, Quat, Vec3, vec3};
use thrust_core::world::Shift;
use thrust_ecs::{Entity, World};
use thrust_scene::{Lamp, MeshId, Spot};
use thrust_world::{Camera, Light, Mirror, Model, Pose};

fn start() -> (World, Mirror, Fake) {
    let mut world = World::default();
    let mirror = Mirror::new(&mut world).unwrap();
    (world, mirror, Fake::default())
}

fn spawn(world: &mut World, position: Vec3) -> Entity {
    world.spawn((Pose::at(position), Model::new(MeshId(0)))).unwrap()
}

fn go(world: &mut World, entity: Entity, position: Vec3) {
    world.get_mut::<Pose>(entity).unwrap().position = position;
}

fn seen(mirror: &Mirror, host: &Fake, entity: Entity) -> Option<Vec3> {
    let transform = host.instances[&(mirror.models.id(entity)?).0]?;
    Some(transform.translation.into())
}

fn near(left: Vec3, right: Vec3) {
    assert!(left.distance(right) < 1e-5, "{left} {right}");
}

#[test]
fn frames_lie_between_two_steps_and_rest_costs_nothing() {
    let (mut world, mut mirror, mut host) = start();
    let entity = spawn(&mut world, Vec3::ZERO);
    let resting = spawn(&mut world, Vec3::Y);
    mirror.follow(&mut world).unwrap();
    mirror.show(&mut host, 0.0).unwrap();
    go(&mut world, entity, Vec3::X);
    mirror.follow(&mut world).unwrap();
    for part in [0.25, 0.75] {
        mirror.show(&mut host, part).unwrap();
        near(seen(&mirror, &host, entity).unwrap(), Vec3::X * part);
    }
    mirror.follow(&mut world).unwrap();
    mirror.show(&mut host, 0.1).unwrap();
    near(seen(&mirror, &host, entity).unwrap(), Vec3::X);
    near(seen(&mirror, &host, resting).unwrap(), Vec3::Y);
    let guided = host.guided;
    assert_eq!(guided, 3);
    mirror.follow(&mut world).unwrap();
    mirror.show(&mut host, 0.5).unwrap();
    assert_eq!(host.guided, guided);
}

#[test]
fn what_leaves_the_world_leaves_the_scene() {
    let (mut world, mut mirror, mut host) = start();
    let [first, second, third] = [0.0, 1.0, 2.0].map(|x| spawn(&mut world, Vec3::X * x));
    mirror.follow(&mut world).unwrap();
    mirror.show(&mut host, 1.0).unwrap();
    assert_eq!(host.instances.len(), 3);
    assert!(world.despawn(first));
    world.remove::<Model>(second).unwrap();
    let fourth = spawn(&mut world, Vec3::Z);
    let short_lived = spawn(&mut world, Vec3::Z);
    mirror.follow(&mut world).unwrap();
    assert!(world.despawn(short_lived));
    mirror.follow(&mut world).unwrap();
    mirror.show(&mut host, 1.0).unwrap();
    assert_eq!(host.instances.len(), 2);
    assert_eq!(mirror.models.len(), 2);
    assert!(mirror.models.id(first).is_none() && mirror.models.id(second).is_none());
    assert!(mirror.models.id(third).is_some() && mirror.models.id(fourth).is_some());
}

#[test]
fn children_are_carried_and_let_go() {
    let (mut world, mut mirror, mut host) = start();
    let parent = world.spawn((Pose::at(Vec3::X),)).unwrap();
    let child = spawn(&mut world, Vec3::X);
    world.set_parent(child, Some(parent)).unwrap();
    mirror.follow(&mut world).unwrap();
    mirror.show(&mut host, 1.0).unwrap();
    near(seen(&mirror, &host, child).unwrap(), Vec3::X * 2.0);
    let mut pose = world.get_mut::<Pose>(parent).unwrap();
    (pose.rotation, pose.scale) = (Quat::from_rotation_y(FRAC_PI_2), 2.0);
    mirror.follow(&mut world).unwrap();
    mirror.show(&mut host, 1.0).unwrap();
    near(seen(&mirror, &host, child).unwrap(), vec3(1.0, 0.0, -2.0));
    world.set_parent(child, None).unwrap();
    mirror.follow(&mut world).unwrap();
    mirror.show(&mut host, 1.0).unwrap();
    near(seen(&mirror, &host, child).unwrap(), Vec3::X);
}

#[test]
fn a_changed_model_is_hidden_or_replaced() {
    let (mut world, mut mirror, mut host) = start();
    let entity = spawn(&mut world, Vec3::X);
    mirror.follow(&mut world).unwrap();
    mirror.show(&mut host, 1.0).unwrap();
    let old = mirror.models.id(entity);
    world.get_mut::<Model>(entity).unwrap().shown = false;
    mirror.follow(&mut world).unwrap();
    mirror.show(&mut host, 1.0).unwrap();
    assert_eq!(
        (mirror.models.id(entity), seen(&mirror, &host, entity)),
        (old, None)
    );
    let mut model = world.get_mut::<Model>(entity).unwrap();
    (model.shown, model.mesh) = (true, MeshId(5));
    mirror.follow(&mut world).unwrap();
    mirror.show(&mut host, 1.0).unwrap();
    assert_ne!(mirror.models.id(entity), old);
    assert_eq!(host.instances.len(), 1);
    near(seen(&mirror, &host, entity).unwrap(), Vec3::X);
}

#[test]
fn leaps_shifts_and_new_scenes_leave_no_trail() {
    let (mut world, mut mirror, mut host) = start();
    let entity = spawn(&mut world, Vec3::ZERO);
    mirror.follow(&mut world).unwrap();
    mirror.show(&mut host, 1.0).unwrap();
    go(&mut world, entity, Vec3::X * 50.0);
    mirror.follow(&mut world).unwrap();
    mirror.leap(entity);
    mirror.show(&mut host, 0.0).unwrap();
    near(seen(&mirror, &host, entity).unwrap(), Vec3::X * 50.0);
    let shift = Shift(I64Vec3::new(1, 0, 0));
    mirror.shift(shift);
    go(&mut world, entity, Vec3::X * 50.0 - shift.meters());
    let guided = host.guided;
    mirror.follow(&mut world).unwrap();
    mirror.show(&mut host, 0.5).unwrap();
    assert_eq!(host.guided, guided);
    let mut other = Fake::default();
    mirror.forget();
    mirror.show(&mut other, 0.5).unwrap();
    near(
        seen(&mirror, &other, entity).unwrap(),
        Vec3::X * 50.0 - shift.meters(),
    );
}

#[test]
fn lights_turn_and_cameras_look_with_their_carrier() {
    let (mut world, mut mirror, mut host) = start();
    let turned = Pose {
        position: Vec3::Y,
        rotation: Quat::from_rotation_y(FRAC_PI_2),
        scale: 1.0,
    };
    let lamp = Lamp {
        position: Vec3::NEG_Z,
        spot: Some(Spot {
            direction: Vec3::NEG_Z,
            up: Vec3::Y,
            inner: 0.2,
            outer: 0.4,
            cookie: None,
        }),
        ..Lamp::default()
    };
    let carrier = world.spawn((turned, Light(lamp))).unwrap();
    let camera = world.spawn((Pose::default(), Camera::default())).unwrap();
    world.set_parent(camera, Some(carrier)).unwrap();
    assert!(mirror.view(1.0, 0.0, 0.0).is_none());
    mirror.follow(&mut world).unwrap();
    mirror.show(&mut host, 1.0).unwrap();
    let shown = host.lamps.values().next().unwrap();
    near(shown.position, vec3(-1.0, 1.0, 0.0));
    near(shown.spot.unwrap().direction, Vec3::NEG_X);
    let view = mirror.view(1.0, 0.0, 0.0).unwrap();
    near(view.eye, Vec3::Y);
    near(view.forward, Vec3::NEG_X);
    assert!(view.reset && !mirror.view(1.0, 0.0, 0.0).unwrap().reset);
}
