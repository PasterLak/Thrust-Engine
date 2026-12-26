# 061 Interface

## Goal
Menus, settings and questions for games, written once and drawn by every renderer, used with mouse, finger, keyboard and gamepad alike. `thrust-ui` knows no renderer and no window, so a menu can be tested without either.

## Interface
```rust
input.read(&window_input, delta);
memory.frame(pen, &Look::for_size(size), &input, size, |ui| {
    ui.panel("menu", Place::Middle, 640.0, |ui| {
        ui.title("Pause");
        ui.slider("Volume", &mut volume, &Slide::default());
        if ui.button("Back to the game") || ui.back() { open = false; }
    });
});
```
- The game calls the widgets each frame with its own values. A widget changes the value and returns whether that happened. `Memory` keeps only what lies between frames: focus, scrolling, glow.
- `Pen` is what a renderer gives: width of a text, a tile, a text, an area to stay inside. `Sheet` (Vulkan) and `Painter` (OpenGL, Metal) are pens. A pen for a board or a test takes four functions.
- `UiInput` can be filled by hand. The feature `window` adds `read` for the `Input` of `thrust-platform`. A game returns `MENU_BUTTONS` from `Host::buttons` while a menu is open.
- `takes_pointer` and `takes_text` tell the game to leave the mouse or the keys to the menu. `is_settled` is true when the next frame would look the same, so that a tool can stop drawing.

| Widget | Use |
|---|---|
| `title`, `label`, `text`, `line`, `gap`, `progress` | show |
| `button`, `entry`, `toggle`, `tabs` | press |
| `slider`, `choice` | press, drag, or left and right |
| `field` | text with a caret, up to a number of letters. Shift or the mouse choose a part, Control goes by words, A, C, X and V work as usual. `Memory::copied` gives what was copied, for `set_clipboard` of `thrust-platform` |
| `panel`, `row`, `scroll`, `enabled`, `shade`, `tip` | arrange |
| `space`, `pen` | room for something of the game's own |

## Rules
- Lengths are for a height of 1080 and are multiplied by `Look::scale`. Colours and sizes are in `Look`.
- A widget is known by its name inside its panel. Two of the same name are told apart by their order.
- A press counts when the button is let go over the widget it began on. What was pressed elsewhere does nothing.
- Up and down go to the nearest widget and round at the ends. Left and right change a slider or a choice and move between columns otherwise. A list follows the focus. The first key only shows the focus, so that nobody presses by mistake.
- After `shade`, everything under it rests until it is no longer called.
- A panel takes the height of what it holds. It is measured in its first frame and shown from the second.
- A text that is too long ends with an ellipsis. A `text` and a hint break into lines by the rules of `specs/052-scripts.md`, a hint at a width of 480. Titles, labels and texts in Arabic or Hebrew start on the right.

## Limits
- Joined scripts are drawn right, but widgets are not mirrored for them, and the caret of a field counts from the left.
- No undo in a field, no input windows of Asian languages.
- The clipboard of the system works on Windows. Browsers take what a game copies, but give nothing back. Elsewhere it lasts only inside the game.
- On OpenGL and Metal the largest radius is 64 pixels.
- Hints and `format!` in the game allocate, widgets at rest do not.

## Acceptance
- `cargo test -p thrust-ui` uses every widget with a pointer and with keys, headless.
- `cargo run --release -p thrust-gl --example interface` opens a settings menu. `-- --try` draws its four pages with both renderers: 0.1 to 0.3 of 255 apart, 16 to 26 µs of CPU time a frame, no allocation, no validation message.
