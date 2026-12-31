mod support;

use std::cell::Cell;
use support::Stage;
use thrust_ui::{Place, Tone, Ui};

fn windows(ui: &mut Ui<'_>) {
    ui.window("One", [100.0, 100.0], 400.0, |ui| {
        ui.button("a");
        ui.button("b");
    });
    ui.window("Two", [300.0, 160.0], 400.0, |ui| {
        ui.button("c");
        ui.button("d");
    });
}

fn order(stage: &Stage, name: &str) -> usize {
    let texts = &stage.notes.texts;
    texts
        .iter()
        .position(|(text, _)| text == name)
        .unwrap_or_else(|| panic!("{name} is not shown"))
}

#[test]
#[cfg(feature = "window")]
fn a_press_within_one_frame_still_counts() {
    use thrust_platform::{Input, Key};
    let mut window = Input::default();
    let mut input = thrust_ui::UiInput::default();
    window.cursor = [0.5; 2];
    window.set(Key::Click, true);
    window.set(Key::Click, false);
    input.finger = true;
    input.rested = [0.5; 2];
    input.read(&window, [100.0; 2], 0.03);
    assert!(input.down && input.pointer == Some([50.0; 2]));
    window.end_frame();
    input.read(&window, [100.0; 2], 0.03);
    assert!(!input.down && input.pointer == Some([50.0; 2]));
}

#[test]
fn a_long_list_opens_where_the_chosen_row_is() {
    let names: Vec<String> = (0..60).map(|index| format!("Mode {index}")).collect();
    let mut stage = Stage::new();
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("menu", Place::Top, 500.0, |ui| {
            ui.pick("Mode", &mut 45, &names);
        });
    };
    stage.run(3, &mut show);
    stage.click_on("Mode", &mut show);
    stage.run(6, &mut show);
    let seen = stage.memory.seen().iter();
    let mut rows = seen.filter(|seen| seen.name == "Mode 45" && seen.level == 1);
    assert!(rows.any(|row| row.shown[3] > 20.0));
}

fn nested(ui: &mut Ui<'_>) {
    ui.panel("menu", Place::Top, 500.0, |ui| {
        ui.scroll("outer", 300.0, |ui| {
            for index in 0..5 {
                ui.button(&format!("above {index}"));
            }
            ui.scroll("inner", 200.0, |ui| {
                for index in 0..8 {
                    ui.button(&format!("inner {index}"));
                }
            });
            for index in 0..5 {
                ui.button(&format!("under {index}"));
            }
        });
    });
}

#[test]
fn a_list_at_its_end_gives_the_wheel_to_the_list_around_it() {
    let mut stage = Stage::new();
    let mut show = nested;
    stage.run(3, &mut show);
    let [left, top, ..] = stage.widget("above 0");
    stage.point([left + 20.0, top + 280.0], &mut show);
    let first = stage
        .memory
        .seen()
        .iter()
        .position(|seen| seen.name == "above 0")
        .unwrap();
    for _ in 0..30 {
        stage.input.scroll = -1.0;
        stage.run(1, &mut show);
    }
    assert!(stage.memory.seen()[first].place[1] < top - 100.0);
    assert!(stage.widget("under 4").len() == 4);
}

#[test]
fn keys_bring_the_focus_of_a_nested_list_into_view() {
    let mut stage = Stage::new();
    let mut show = nested;
    stage.run(3, &mut show);
    for _ in 0..12 {
        stage.step([0, 1], &mut show);
        stage.run(4, &mut show);
    }
    assert!(stage.widget("inner 6")[3] > 30.0);
    let seen = stage.memory.find("inner 6").unwrap();
    assert!(seen.shown[3] > 30.0, "{seen:?}");
}

#[test]
fn a_window_keeps_its_place_and_a_fold_stays_open() {
    let mut stage = Stage::new();
    let mut show = |ui: &mut Ui<'_>| {
        ui.window("Bag", [100.0, 100.0], 300.0, |ui| {
            ui.fold("More", |ui| ui.label("inside"));
        });
    };
    stage.run(3, &mut show);
    stage.click_on("More", &mut show);
    let [x, y] = stage.place("Bag");
    stage.press([x, y], &mut show);
    stage.point([x + 200.0, y + 100.0], &mut show);
    stage.release(&mut show);
    stage.run(200, &mut |_| {});
    stage.run(3, &mut show);
    assert_eq!(stage.place("Bag"), [x + 200.0, y + 100.0]);
    assert!(stage.shows("inside"));
    let saved = stage.memory.save();
    let mut other = Stage::new();
    other
        .memory
        .load(&format!("{saved}moved nonsense\nopen\nmoved 5 NaN 2\n"));
    other.run(3, &mut show);
    assert_eq!(other.place("Bag"), [x + 200.0, y + 100.0]);
    assert!(other.shows("inside"));
}

#[test]
fn a_pressed_window_comes_to_the_front() {
    let mut stage = Stage::new();
    let mut show = windows;
    stage.run(3, &mut show);
    assert!(order(&stage, "One") < order(&stage, "Two"));
    let [x, y] = stage.place("One");
    stage.click([x, y], &mut show);
    stage.run(1, &mut show);
    assert!(order(&stage, "One") > order(&stage, "Two"));
    let [left, top, width, height] = stage.widget("b");
    stage.point([left + width - 20.0, top + height * 0.5], &mut show);
    stage.run(1, &mut show);
    stage.memory.wants_keys();
    let [x, y] = stage.place("Two");
    stage.click([x + 250.0, y], &mut show);
    stage.run(1, &mut show);
    assert!(order(&stage, "One") < order(&stage, "Two"));
}

#[test]
fn both_splits_are_moved_by_mouse_and_keys() {
    let shares = [0.5, 0.5].map(Cell::new);
    let mut stage = Stage::new();
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("menu", Place::Top, 600.0, |ui| {
            let mut share = shares.each_ref().map(Cell::get);
            ui.split("across", &mut share[0], 200.0, |ui, _| ui.label("side"));
            ui.split_down("down", &mut share[1], 200.0, |ui, _| ui.label("part"));
            shares[0].set(share[0]);
            shares[1].set(share[1]);
        });
    };
    stage.run(3, &mut show);
    stage.step([0, 1], &mut show);
    for _ in 0..3 {
        stage.step([1, 0], &mut show);
    }
    assert!(shares[0].get() > 0.52, "{shares:?}");
    stage.step([0, 1], &mut show);
    stage.step([-1, 0], &mut show);
    assert!(shares[1].get() < 0.49, "{shares:?}");
}

#[test]
fn notices_wait_in_a_line_and_leave() {
    let mut stage = Stage::new();
    let mut show = |_: &mut Ui<'_>| {};
    for index in 0..6 {
        stage.memory.say(&format!("Saved {index}"), Tone::Plain);
        stage.memory.say(&format!("Saved {index}"), Tone::Plain);
    }
    stage.run(20, &mut show);
    assert!(stage.shows("Saved 3") && !stage.shows("Saved 4") && !stage.memory.is_settled());
    stage.run(200, &mut show);
    assert!(!stage.shows("Saved 3") && stage.shows("Saved 5"));
    stage.run(200, &mut show);
    assert!(!stage.shows("Saved 5"));
    stage.run(2, &mut show);
    assert!(stage.memory.is_settled());
}

#[test]
fn what_leaves_cannot_be_pressed() {
    let (mut stage, open, clicks) = (Stage::new(), Cell::new(true), Cell::new(0));
    let mut show = |ui: &mut Ui<'_>| {
        ui.appear("box", open.get(), |ui| {
            ui.panel("menu", Place::Top, 500.0, |ui| {
                clicks.set(clicks.get() + i32::from(ui.button("Go")));
            });
        });
    };
    stage.run(60, &mut show);
    stage.click_on("Go", &mut show);
    assert_eq!(clicks.get(), 1);
    open.set(false);
    stage.run(1, &mut show);
    assert!(stage.shows("Go") && !stage.memory.takes_pointer());
    stage.click_on("Go", &mut show);
    assert_eq!(clicks.get(), 1);
    stage.run(60, &mut show);
    assert!(!stage.shows("Go"));
}
