# 061 Interface

## Goal
Menus, settings, inventories and tools for games and programs, written once and drawn by every renderer, used with mouse, finger, keyboard and gamepad alike. `thrust-ui` knows no renderer and no window, so an interface can be tested without either.

## Interface
```rust
input.read(&window_input, size, delta);
memory.frame(pen, &Look::for_screen(&Screen::of(window, input.finger)), &input, size, |ui| {
    ui.panel("menu", Place::Middle, 640.0, |ui| {
        ui.title("Pause");
        ui.slider("Volume", &mut volume, &Slide::default());
        if ui.button("Back to the game") || ui.back() { open = false; }
    });
});
```
- The program calls the widgets each frame with its own values. A widget changes the value and returns whether that happened. `Memory` keeps only what lies between frames: focus, scrolling, glow, the undo steps of a field.
- `Pen` is what a renderer gives: width of a text, a tile, a text, a picture, an area to stay inside. `Sheet` (Vulkan), `Painter` (OpenGL, Metal, alone or over a scene with `Renderer::paint`) and `BoardPen` (boards in the world and in a headset) are pens.
- `UiInput` can be filled by hand. The feature `window` adds `read` for the `Input` of `thrust-platform`, whose cursor goes from 0 to 1. A game returns `MENU_BUTTONS` from `Host::buttons` while a menu is open.
- `takes_pointer` and `takes_text` tell the game to leave the mouse or the keys to the menu. `is_settled` is true when the next frame would look the same, so that a tool can stop drawing. `cursor` is the shape the mouse should have, `Window::shape_cursor(cursor.name())` shows it.
- A tool that places everything itself, such as ThrustEditor, calls `open`, any number of `part` and `close` in place of `frame`. `feel` gives it the presses of its own places and shares the pointer with the widgets, `Draft` is a text being written with caret, chosen part and undo.

| Widget | Use |
|---|---|
| `title`, `label`, `text`, `paragraph`, `line`, `gap`, `progress`, `picture`, `bars` | show |
| `button`, `button_in` (a `Tone`), `picture_button`, `entry`, `toggle`, `tabs`, `fold` | press |
| `slider`, `choice`, `pick` (list that opens), `number` (calculates what is written, `2+3*4`), `color` | choose a value |
| `slot`, `drag`, `dropped` | cells of an inventory, things dragged between any widgets |
| `menu_button`, `menu` | list of orders, the second for the other mouse button or a long press |
| `field`, `area` | text of one or many lines with a caret, a chosen part, copying and undo. Returns whether the text changed. `accepted` is Enter, `finished` is the end of writing, Escape brings the old text back |
| `panel`, `panel_with`, `hud`, `window` | stand on the screen. A `hud` never takes the pointer, a `window` is moved by its title, `stretched` is a window that also changes its size by its corner. `at` fills a place that the program chose |
| `row`, `columns` (shares or fixed widths side by side), `rows` (the same for a height, 0 takes what is left), `grid`, `tiles`, `aligned`, `split`, `styled`, `enabled`, `shade`, `tip` | arrange |
| `ask` (yes or no over everything), `say` (notices that leave by themselves), `appear`, `faded`, `ease` | come and go |
| `rich` (`[accent]`, `[#ff8800]`, `[/]`, `[key:E]`, `[pic:3]` inside of a text), `hints`, `binding`, `bind` (with `Actions`) | keys and their signs, a key that is asked for |
| `stick`, `round_button`, `round_picture` with a white picture in the color of the text (several fingers at once), `wheel`, `marker`, `map`, `letters_board`, `Slot::wait` | play |
| `table`, `cell`, `branch`, `graph`, `menu_bar`, `shortcut` | programs |
| `split_down`, `sideways` | arrange further |
| `scroll`, `list` (builds only the rows that are seen), `journal` (stays at its end) | long contents |
| `touch`, `tile`, `write`, `draw`, `nine`, `space`, `pen` | a widget of the program's own |

## Tree
`Tree` is the same interface as data, like a scene: nodes with a name, a parent and children, found by a path (`menu/row/play`), added, copied, moved and removed while it runs.
```rust
let menu = tree.add(tree.root(), Node::panel("menu", Place::Middle, 640.0));
let play = tree.add(menu, Node::button("play", "Play").hint("Go on"));
tree.show(ui);
if tree.pressed(play) { start(); }
```
- It draws through the widgets above and may stand inside a panel of the simple form, and `Kind::Own` hands a place back to it, so both forms mix in one frame.
- There are no callbacks. `pressed`, `changed`, `accepted` and `events` tell what happened in the last `show`.
- A `NodeId` of a removed node finds nothing, also when its place is used again.
- A row shows up to 16 nodes. `Pages` shows one child, a node with `shown = false` takes no room.

## Tree as a file
`tree.save()` writes one line a node, two spaces deeper for each parent, and `Tree::load(text)` reads it. `save_with` and `load_with` turn pictures into names and back. An error names its line.
```
panel menu place=middle width=640
  title head text="Pause"
  button play text="Play" tone=accent hint="Go on"
```

## Rules
- Windows are drawn after the panels, the pressed one in front. A question called inside of a window comes to the front with it. Places of windows and open folds are kept, up to 256 of each, and `Memory::save` and `load` carry them over to the next start.
- A list at its end gives the wheel and the finger to the list around it. `reveal` brings the last widget into view.
- Letters typed while a list of choices is open search in it. Shift and the wheel move what is `sideways`.
- What leaves with `appear` cannot be pressed.
- Lengths are for a height of 1080 and are multiplied by `Look::scale`. `Look::for_screen` also looks at the density of the screen, makes rows at least 40 points high for fingers, keeps away from notches and holds the interface together on very wide screens.
- Colours are a `Paint` (dark, `light`, `contrast` or own), sizes are in `Look`, and a `Skin` puts pictures of nine parts behind panels and widgets. `styled` changes them for a part of a panel.
- A widget is known by its name inside its panel. Two of the same name are told apart by their order. `key` gives a name to the next widget whose text changes, `within` to a group.
- A press counts when the button is let go over the widget it began on. Only what lies on top feels the pointer and the wheel.
- A finger that moves along a list scrolls it, and the list rolls on when it is let go. A finger that moves along a slider moves the slider. Resting on a widget is the other mouse button.
- Up and down go to the nearest widget and round at the ends. Left and right change a value or move between columns otherwise. Tab goes in order. A list follows the focus. The first key only shows the focus, so that nobody presses by mistake.
- After `shade`, everything under it rests until it is no longer called, then the focus returns to where it was. `back` is given to the top only, and once.
- A panel takes the height of what it holds. It is measured in its first frame and shown from the second. One that is higher than the screen scrolls.
- A hint belongs to what stands before it, and is also shown for resting widgets and for the focus of keys.
- A text that is too long ends with an ellipsis. A `text` and a hint break into lines by the rules of `specs/052-scripts.md`. Titles, labels and texts in Arabic or Hebrew start on the right.

## Input methods
Chinese, Japanese and Korean are typed through the input method of the system. `window.write_at(memory.writing_at())` once a frame turns it on while a field is open and puts its list of words beside the caret.
- The word in the making is shown in the field, marked like chosen text, and is not in the value until the player accepts it. It replaces chosen text only then.
- `Input::composing` holds that word, a finished one comes as letters in `Input::typed`. Keys that the input method uses never reach the game.
- On phones `write_at` also shows and hides the keyboard of the system. Browsers have no input method here.
- Tested headless. Not tried yet with a real input method on any system, nor on phones.

## Pictures
A `PictureId` belongs to its pen. On Vulkan it is `picture_id(image)` of a loaded picture. `Painter::add_picture` puts one into a store of 2048 by 2048 pixels (16 MiB), made when the first picture comes, with up to three smaller versions for sharp drawing below its size. A full store is an error. `BoardPen` takes a list.

## Checking a layout
`prove(SCREENS, |ui| ...)` runs an interface on 28 screens, from phones to very wide ones, without a renderer, and returns what is cut, outside, overlapping, too small for a finger or too small to read. `Memory::watch` keeps a list of the widgets with their places, for tests and agents: `find("Play")`.

## Limits
- Joined scripts are drawn right, but widgets are not mirrored for them, and the caret of a field counts from the left.
- One font per pen, and signs of gamepad buttons have the letters of Xbox. `rich` texts are written from the left only.
- The clipboard of the system works on Windows and macOS, on Linux through `wl-copy` or `xclip`. Browsers take what a game copies, but give nothing back. On phones it lasts only inside the game.
- On OpenGL and Metal corners with a radius over 64 pixels are stretched, so their edge shows steps, and pictures have no round corners.
- `format!` in the program allocates, widgets at rest do not.

## Acceptance
- `cargo test -p thrust-ui --features window` uses the widgets with a pointer, a finger and keys, headless, and counts allocations.
- `bash tools/bench.sh all thrust-ui`, on the machine of `specs/009-quality.md`: 100 buttons 5 µs a frame, 1000 buttons 55 µs, 1000 nodes in the grid of a tree 80 µs, a list of 100 000 rows 1 µs.
- `cargo run --release -p thrust-gl --example interface` opens a settings menu. `-- --try` draws its eleven pages with both renderers: 0.1 to 0.3 of 255 apart, 2 to 10 µs of CPU time a frame, 20 µs for the page with a table and a graph, no allocation, no validation message.
