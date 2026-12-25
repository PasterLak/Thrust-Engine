# 045 Vehicles

## Goal
Cars, trucks and buggies that drive in the rigid body world, headless and the same on every run.

## Interface
- `RigidBodies::add_vehicle(&VehicleDesc)` adds a body with a lowered center of mass and any number of wheels. Forward is -z, up is +y. `drive` sets `Controls`, `wheels` gives the place of each wheel for `Renderer::guide`, its ground and how much it slides, for smoke and marks. `vehicle_speed` is the speed ahead, `vehicle_body` the body for everything else.
- `WheelDesc::mount` is the center of the wheel with its spring fully pressed. `travel` is the way down from there.
- `VehicleDesc::sag` is the share of the travel that the weight takes up at rest. Stiffness follows from it, so a heavier car needs no new numbers. `damping` 1 is critical.
- `force` is the pull at low speed in newton, `power` limits it in watt, `fastest` is the speed at which air takes all power.
- `Controls::throttle` below zero brakes a car that rolls ahead, then backs up. `steer` 1 is left.

## Model
- Each step of 1/120 s casts one ray per wheel. Spring, damper and an end stop push along the normal of the ground.
- The tyre asks for the impulse that would stop its slip, so a parked car stands still on a hill. Sideways it is limited by a curve of the slip angle with its peak at 7 degrees, together with drive and brakes by grip times load. A locked wheel slides against its motion with 0.8 of the grip.
- All wheels read the speed of the body before any of them pushes, so left and right are equal.
- Wheels push back on what they stand on. Moving ground carries the car.
- Steering is limited to what the tyres can hold at the speed.
- A car without throttle below 0.4 m/s holds its brakes, falls asleep and costs nothing. `Surroundings::fastest` does not hold for vehicles.

## Limits
- One ray per wheel: a wheel climbs a kerb at once, not over its round front.
- No gears, engine speed, locked differentials or tracks.

## Cost
`cargo run --release -p thrust-physics --example measure`: 100 driven cars 0.93 ms a frame at 60 frames a second, one car 0.01 ms, 100 parked cars below 0.001 ms.

## Acceptance
- Tests: rest and sleep, 100 km/h in 4 to 9 s, braking within 1.5 of the ideal way, circle of the wheels within 12 percent, a 20 degree hill, a landed jump, handbrake turn, backing up, equal runs.
- `cargo run --release -p thrust-render --example driving` opens a track with a jump and crates. With `--check` a program drives a round.
