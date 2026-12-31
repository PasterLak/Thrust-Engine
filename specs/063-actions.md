# 063 Actions

## Goal
A game asks for "jump", not for a key. Players choose their own keys and buttons, and the choice is kept.

## Interface
`Actions` in `thrust-platform`, next to `Input`.
```rust
let mut actions = Actions::new(&[
    Action::new("jump").key(Key::Up).button(Button::South),
    Action::new("fire").key(Key::Click).button(Button::RightTrigger),
]);
actions.update(input, delta);
if actions.pressed(JUMP) { .. }
```
- An action is known by its place in the list, so asking costs an index. Up to two keys and two buttons each, either of them acts. Mouse buttons are keys.
- Each of them may be a combination of up to three: `.keys(&[Key::Crouch, Key::Back])` is Ctrl and S, `.buttons(&[Button::LeftShoulder, Button::South])` is LB and A. The parts before the last one are held first, the last one starts the action. Left and right Ctrl, Shift and Alt are the same there.
- The longest combination acts alone: with Ctrl held, S does not also walk back, and does not start to when Ctrl is let go. An action on Ctrl itself still acts.
- `pressed`, `held`, `released`, `seconds` since it is held, `value` from 0 to 1 for triggers and the left stick. `plane([left, right, down, up])` joins four actions to a direction that is never longer than 1. `Actions::look` joins mouse and right stick.
- `ask(action, slot)` waits for the next key or button and binds it. Ctrl, Shift, Alt, the shoulders and the triggers wait for what is pressed while they are held, and are bound alone when let go. `answer` says `Waiting`, `Bound` or `Cancelled`. Escape and Start cancel. Nothing acts while waiting, nor until everything is let go once.
- A new key is taken from another action that has it, which `taken_from` names. Actions of different groups, for example walking and driving, may share a key. Group 0 shares with nobody.
- `save` writes a line per action, `load` reads it. Unknown actions are skipped, missing ones keep their first keys, a broken text changes nothing. `Key::name` and `Button::name` are for menus and files.

## Rules
- A game that uses `Actions` returns an empty layout from `Host::buttons`, or gamepad buttons arrive twice. While a menu is open it returns `MENU_BUTTONS`.
- Keys go by their place on the keyboard. The name is that of the key on an American one.

## Acceptance
Headless tests: keys, triggers and sticks drive actions, a key moves from its rival without acting, the longest combination acts alone, bindings survive as text, all names read back.
