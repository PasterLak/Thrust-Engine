# 082 Zones and layers

## Goal
A game learns who comes and goes, and says which bodies meet, without reaching around `thrust-physics` to Rapier.

## Layers
- `RigidBodies::set_layers(body, Some(Layers { on, meets }))`: `on` holds the layers of the body, `meets` those it touches, one bit each, `MOST_LAYERS` (30) of them. Two bodies touch when each meets a layer of the other.
- Ground, walls, the walker, pushers and bodies without layers meet everything. `None` takes the layers of a body away.
- `aim_among(layers, ..)` is `aim` for some layers. What meets everything stops such a ray too.
- Changing the layers wakes the body, but not what lies on it.
- Ropes, cloth, soft bodies and water do not know layers and meet every body.

## Zones
- `add_zone(shape, rotation, position)` makes a room that notices and never touches. `move_zone` moves it, `remove_zone` takes it away. A number is never used again.
- `crossings` lists who entered or left during the last `advance`, in the order of the steps and then of the zones. A list that is not read is dropped by the next `advance`, so it cannot grow.
- `inside` lists who is in the zone now, sorted. A visitor is the walker or a body. A broken thing is named by the body that carries the piece.
- `set_zone_layers` limits a zone to bodies on some layers. The walker is always noticed.
- Each step of 1/120 s looks once. What crosses a zone within one step is not seen.
- Zones are no colliders: rays, ropes, water and the solver do not know them, and a run with zones has the same bits as one without.
- Fixed bodies are not noticed. Zones move with the origin. Without zones nothing is computed. A world at rest looks again only when a zone or the walker moved.

## Acceptance
Tests in `layers.rs` and `zones.rs`: pairs of layers, rays among layers, a ball that falls through a zone with the same path as without it, a walker and a resting ball in a world at rest, a shift of the origin.
