# 048 Cutscenes

## Goal
A scene of cameras, clips, moving things, sounds and events that plays the same at any frame rate and can be scrubbed.

## Interface
`Timeline` in `thrust-animation` is plain data, `Director` is the clock.
- `Curve<T>` has keys of numbers, places or turns. The `Ease` of a key says how the way to the next one goes: `Hold`, `Linear` or `Smooth`. Smooth curves pass every key without a jump in speed when the keys are of one curve, and stand still at the first and last one.
- `Take` is a camera from a moment on: `eye`, `aim` (toward a place or a turn), `roll` and `field` in time of the take. `blend` seconds fade from the take before, 0 cuts. The one that starts last is shown, so takes are given in order. `Timeline::lens(time)` gives eye, turn and field of view.
- `Play` shows a clip on an actor between two moments with a start, a speed, a loop and a fade in. A later one covers an earlier one while it fades, so they should overlap by the fade. `Timeline::act` writes the pose, or returns `false` when the actor has nothing to do.
- `Path` moves an actor or a thing (`Timeline::place`). `values` are free numbers, such as the hour or the strength of a lamp.
- `Mark` is an event with a number, `Noise` a sound with its length.
- `Director::advance(timeline, delta, beat)` moves the clock and calls `beat` for `Mark`, `Sound { sound, start }`, `Silence` (stop all sounds of the scene) and `End`. `seek` jumps, `pause` stops and goes on, `speed` slows down or speeds up.

## Rules
- Everything seen is a function of the time alone. Nothing is added up from frame to frame, except the clock, which is a 64-bit number.
- An event comes once, in order of time, in the frame that reaches it. A frame that passes several brings all of them. `start` tells how far into the sound the frame already is, for `Space::play_from`.
- `seek` brings no marks: a program that changes its world in a mark must be able to set that world for a time. It stops all sounds and starts those that would be heard, in their middle.
- Physics is not part of a timeline and does not scrub.
- No heap allocation while playing.

## Limits
- Events are searched in the whole list each frame. That suits hundreds, not many thousands.

## Acceptance
Tests of `thrust-animation`: the same events at 240, 60, 7 and 2 frames a second and in one step, the same camera and pose when a moment is played or sought, cameras without jumps, pause.
