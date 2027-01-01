# 085 Accessibility

## Goal
A game made with the engine can be played by people who see, hear or move differently, and a test tells when an interface shuts them out.

## Design
| Need | What there is |
|---|---|
| Larger letters | `Screen::zoom`, checked on 28 screens by `prove`, which also finds letters that are too small |
| Stronger colours | `Paint::contrast()`, `Paint::weak` names weak pairs |
| No mouse | Every widget works by keys and gamepad, the focus is framed in the accent colour |
| Other keys | `binding` shows and changes a control (`specs/061-interface.md`) |
| Other languages | `specs/052-scripts.md`, input methods in `specs/061-interface.md` |

- `contrast(front, back)` is the ratio of WCAG 2, from 1 to 21. A colour that lets the game through is judged over black and over white, and the worse one counts.
- `paint.weak(READABLE)` lists pairs below 4.5 for letters and below 3 for marks: text and faint text on panels and widgets, labels on coloured buttons, the accent and danger colours on what lies under them. A game with its own `Paint` asserts that the list is empty. Pictures of a `Skin` are not judged.
- The paints of the engine have no weak pair, `Paint::contrast()` none even at a ratio of 6. Labels on coloured buttons are dark or light, whichever reads better.

## Limits
- Nothing is read aloud: the interface is not told to the screen readers of the systems.
- There is no filter for colour blindness. Games must not tell things by colour alone.

## Planned
- Tell name, role and value of the focused widget, so that a game or a screen reader can speak it.
- Subtitles with speaker and direction.
- A setting that calms shaking, flashes and motion blur together.

## Acceptance
- `cargo test -p thrust-ui contrast` checks the scale and the paints of the engine.
