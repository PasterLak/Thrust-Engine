# 051 Faces

## Goal
A character says a line and the lips follow, without marking the line by hand. Recorded expressions play on the same face.

## Interface
- `Speech::new(samples, rate)` hears a whole line once, when it is loaded. `Speech::at(time)` gives seven weights from 0 to 1: `Open` (ah), `Middle` (eh), `Wide` (ee), `Round` (oh), `Narrow` (oo), `Closed` (m, b, p) and `Hiss` (s, sh, f). They are a function of time alone, so a line works with a timeline (048) and can be scrubbed. `thrust_audio::Clip` gives `samples` and `rate`.
- `thrust_asset::morph_names(store, source)` reads the names of morph targets in the order of `Pose::morphs`.
- `Mouth::new(names)` finds the targets of the mouth: a set of visemes (`viseme_aa`, `aa`, `A` and so on) or the parts of the 52 ARKit shapes (`jawOpen`, `mouthPucker`, ...). `Mouth::from_rules` takes any other face. `Mouth::speak(pose, visemes, amount)` adds the weights to a pose after its clips.
- `expressions(table, names, rate)` turns a CSV with one column for each shape, as phones record it, into a `Clip` with a morph track. Unknown columns are left out.

## How a line is heard
- 100 moments a second, 25 ms each. Sound is brought to about 10 kHz. What is lost there, and quick changes of sign, mark a hiss.
- Linear prediction of order 12 gives the resonances of the throat as roots of a polynomial. The two lowest narrow ones are compared with a table of vowels. Everyday English forms are in it beside the textbook ones, since "you" and "oh" lie far from those.
- The median pitch of the line gives the size of the throat, which moves all resonances.
- A silence of 30 to 160 ms inside speech closes the lips, a longer one lets them rest. A mean over 50 ms smooths, and lips lead the sound by 40 ms, as real ones do.

## Cost
19 ms for 10 s of sound at 48 kHz (`cost_of_speech`, not measured alone). `at` and `speak` read two moments and add a few numbers.

## Limits
- Vowels of voices above about 230 Hz are heard less surely, "ah" may look like "oh": the tones of the voice are then farther apart than the resonances.
- Music or noise under the voice disturbs it. Teeth on lips (f, v) and tongue sounds are not told apart.
- Whole lines only, no live microphone.
- Names are read by the engine, the weights for ARKit shapes were set by hand and not yet judged on a real face.

## Acceptance
Tests of `thrust-animation` with made voices of 105, 125, 200 and 220 Hz: five vowels and a hiss are told apart, lips close between syllables, open within 60 ms of the sound and rest in silence. Both kinds of face speak, a recorded table becomes a clip.
A line of the Windows voice was read by eye: "ah", "see", "you", "too", "papa", "mama" and "yes" give the expected shapes, "oh no" gives open ones instead of round.
