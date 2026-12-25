# 042 Breaking

## Goal
Walls, panes and crates break where they are hit, with exact pieces and no work while they stand.

## Pieces
- `thrust_asset::shatter` cuts a closed convex mesh along the planes between seeds, so the pieces fill the whole without gaps. It runs when a scene is loaded, never in a frame.
- A `Shard` has its old surface in `outside`, the new faces in `inside`, so both can have their own material, a center, a volume and `bonds` with the area shared with each neighbour.
- `seeds` scatters points in the bounds of a mesh, half of them around a focus for small pieces where a hit is expected. Equal seeds give equal pieces.
- A concave thing is made of several convex ones.

## Physics
- `RigidBodies::add_breakable` takes `Piece`s and `Seam`s. Pieces joined by seams are one body. A group with an anchored piece is fixed, any other falls.
- A seam breaks after impulses of `Seam::strength` newton seconds in all. An impulse counts fully at its point and fades to nothing at `BreakDesc::reach`. Contacts weaker than the weakest seam are ignored, so a weak seam needs more strength than the thing's own weight puts on it.
- `strike` hits from outside, as an explosion or a bullet does. It returns how many seams broke.
- Each step takes the four strongest contacts. When a fixed thing breaks, the impulse is shared by mass between the striker and the freed pieces, so a heavy ball goes on through a pane.
- Freed pieces pass blows on to the pieces that still stand.
- Bodies are created once and switched on when a group splits. The hulls of pieces are 3 percent smaller than what is drawn, so neighbours do not push each other apart.
- `pieces` reports the pieces that moved since the last call, for `Renderer::guide`. `piece_body` names the body that carries a piece now.
- Things start asleep like all bodies. `release` starts a fall.

## Limits
- Pieces do not break again.
- Splitting allocates, standing and falling do not.

## Acceptance
- Volumes of all shards add up to the whole, and every bond has two equal sides.
- A wall stands until struck, a light ball stops at it, a heavy one goes through, a crate breaks when it falls.
- `cargo run --release -p thrust-render --example breaking` opens a yard to walk through and throw balls. With `--check` it breaks a wall, a pane and a crate without validation messages, and prints the time physics takes.
