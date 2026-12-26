# 073 Joints

Doors, levers, lifts, crane arms, hanging lamps and springs in `thrust-physics`, on the joints of Rapier. No window or GPU is needed.

## Use
- `RigidBodies::join(&JointDesc)` ties a body to another one or to the world and returns the number of the joint. `JointDesc::to_world` and `between` fill in the rest: no friction, no breaking, the joined bodies do not collide with each other.
- `at` and `other_at` are places in the world at the moment of joining, one on each body. They are the same for everything but a spring.
- Kinds: `Fixed`, `Hinge` and `Slider` with an axis in the world and optional limits, `Ball`, `Spring` with a length, a stiffness in N/m and a damping in N s/m.
- The angle or way is zero as the bodies stood when they were joined. A hinge counts within half a turn to each side, so its limits lie there too.
- `power(joint, Motor)`: `Speed` turns or pushes at a speed, `Place` goes to an angle or way and gets there in about four times `1 / quickness` seconds. Both give at most `most` N m or N. `Off` leaves `friction` alone: a door stays where it was let go.
- `joint` returns the angle or way, its speed and the force in the joint in N. A joint above `breaks_at` breaks by itself, `take_broken` names those since the last call. `part` takes one away. A number is never used again.
- `physics.joint` refuses missing bodies, a body joined to itself, an axis without direction and limits in the wrong order.

## Rules
- Anchors to the world hang on one fixed body that moves with the origin.
- A joint at rest costs nothing: joined bodies sleep like others. `power` and `part` wake them.
- Motors are those of Rapier, told a new speed in every step. The first `join` lets the solver keep the forces of joints between steps: without that an arm of 1 m sagged by 10 degrees. What the solver still misses is learned from the missing speed, so `Place` holds a load without sag.
- A body with a long arm and hardly any inertia of its own, such as a small ball joined 1 m away, gets soft. Give links their real shape.
- `load` is exact for a single joint and up to 17 % too high in the middle of a chain with motors, because Rapier mixes its equations there.
- A blocked motor may fall asleep, one on its way stays awake.

## Cost
200 beams, each on its own running motor: 356 µs per step of 1/120 s with their bodies, Intel Core i7-12700K, one thread. `cargo test --release -p thrust-physics --lib joints::tests::cost -- --ignored --nocapture`.

## Acceptance
Headless tests against computed values: the period of a pendulum and of a spring, the sag of a spring, the force of a hanging weight, a door at its limit and held by friction, a crane arm that carries 90 % and drops 125 % of its load, an arm of two links with a hanging load, a lift with a passenger, a motor between two free bodies that leaves their centre at rest, a rusty hinge that does not creep, breaking, a shift of the origin.
