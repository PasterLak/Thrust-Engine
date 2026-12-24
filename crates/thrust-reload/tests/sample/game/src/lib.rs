use thrust_core::{EventLog, Result};
use thrust_ecs::{
    Commands, Component, Entity, Query, RandomStream, ResMut, Resource, ScheduleBuilder, World,
};
use thrust_reflect::{Registry, reflect};
use thrust_reload::Project;

struct Body {
    height: f32,
    speed: f32,
    name: String,
}
reflect!(struct Body { height, speed, name });
impl Component for Body {}

struct Spark {
    life: u32,
}
reflect!(struct Spark { life });
impl Component for Spark {}

struct Score {
    points: u32,
    bonus: u32,
}
reflect!(struct Score { points, bonus });
impl Resource for Score {}

fn fall(mut random: RandomStream, mut score: ResMut<Score>, mut bodies: Query<&mut Body>) {
    bodies.each(|body| body.height += body.speed * random.unit());
    score.points += 1;
}

fn settle(mut bodies: Query<&mut Body>) {
    bodies.par_each_grain(8, |body| body.speed *= 0.999);
}

fn spark(mut commands: Commands, mut log: ResMut<EventLog>, mut sparks: Query<(Entity, &mut Spark)>) {
    sparks.each(|(entity, spark)| {
        spark.life -= 1;
        if spark.life == 0 {
            commands.despawn(entity);
            log.push("game.spark", "a spark went out");
        }
    });
    commands.spawn((Spark { life: 9 },));
}

fn start(world: &mut World) -> Result<()> {
    world.insert_resource(Score { points: 0, bonus: 7 });
    world.insert_resource(EventLog::new(16));
    for index in 0..500u16 {
        world.spawn((Body {
            height: f32::from(index),
            speed: 1.0,
            name: format!("body {index}"),
        },))?;
    }
    Ok(())
}

fn types(registry: &mut Registry) {
    registry.component::<Body>().component::<Spark>();
    registry.resource::<Score>();
}

fn systems(builder: &mut ScheduleBuilder) {
    let systems = [builder.add(fall), builder.add(settle), builder.add(spark)];
    builder.chain(&systems);
}

pub const PROJECT: Project = Project {
    types,
    systems,
    start,
};

thrust_reload::export!(PROJECT);
