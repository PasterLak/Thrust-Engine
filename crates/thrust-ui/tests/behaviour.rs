mod support;

use std::cell::{Cell, RefCell};
use support::{SIZE, Stage};
use thrust_ui::{Edit, Look, Place, Role, Screen, Slide, Ui};

#[test]
fn pressing_the_name_of_a_slider_keeps_its_value() {
    let (mut stage, volume) = (Stage::new(), Cell::new(0.7));
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("menu", Place::Middle, 500.0, |ui| {
            let mut value = volume.get();
            ui.slider("Volume", &mut value, &Slide::default());
            volume.set(value);
        });
    };
    stage.run(3, &mut show);
    stage.click(stage.place("Volume"), &mut show);
    assert_eq!(volume.get(), 0.7);
    let [left, top, width, height] = stage.widget("Volume");
    stage.click([left + width * 0.45, top + height * 0.5], &mut show);
    assert!(volume.get() < 0.3);
}

#[test]
fn back_closes_only_what_lies_on_top() {
    let (mut stage, menu, asks) = (Stage::new(), Cell::new(true), Cell::new(true));
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("menu", Place::Middle, 500.0, |ui| {
            ui.button("Play");
            menu.set(menu.get() && !ui.back());
        });
        if asks.get() {
            ui.shade();
            ui.panel("question", Place::Middle, 300.0, |ui| {
                ui.button("No");
                asks.set(!ui.back());
            });
        }
    };
    stage.run(3, &mut show);
    stage.back(&mut show);
    assert_eq!((menu.get(), asks.get()), (true, false));
    stage.run(2, &mut show);
    stage.back(&mut show);
    assert!(!menu.get());
}

#[test]
fn the_focus_returns_when_a_question_closes() {
    let (mut stage, asks, last) = (Stage::new(), Cell::new(false), Cell::new(""));
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("menu", Place::Middle, 500.0, |ui| {
            for name in ["Play", "Options", "Leave"] {
                if ui.button(name) {
                    last.set(name);
                    asks.set(true);
                }
            }
        });
        if asks.get() {
            ui.shade();
            ui.panel("question", Place::Middle, 300.0, |ui| {
                if ui.button("No") {
                    asks.set(false);
                }
            });
        }
    };
    stage.run(3, &mut show);
    stage.memory.focus("menu", "Leave");
    stage.run(1, &mut show);
    stage.accept(&mut show);
    stage.run(2, &mut show);
    assert!(asks.get());
    stage.accept(&mut show);
    stage.run(2, &mut show);
    assert!(!asks.get());
    last.set("");
    stage.accept(&mut show);
    assert_eq!(last.get(), "Leave");
}

#[test]
fn a_key_keeps_a_widget_whose_text_changes() {
    let (mut stage, ready, clicks) = (Stage::new(), Cell::new(0), Cell::new(0));
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("menu", Place::Middle, 500.0, |ui| {
            if ui.key("ready").button(&format!("Ready {}", ready.get())) {
                clicks.set(clicks.get() + 1);
            }
        });
    };
    stage.run(3, &mut show);
    stage.press(stage.place("Ready 0"), &mut show);
    ready.set(1);
    stage.run(1, &mut show);
    stage.release(&mut show);
    assert_eq!(clicks.get(), 1);
}

#[test]
fn a_list_under_another_panel_does_not_move() {
    let mut stage = Stage::new();
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("back", Place::At([100.0, 100.0]), 500.0, |ui| {
            ui.scroll("list", 300.0, |ui| {
                for index in 0..30 {
                    ui.button(&format!("Row {index}"));
                }
            });
        });
        ui.panel("front", Place::At([100.0, 100.0]), 500.0, |ui| {
            ui.space(300.0);
        });
    };
    stage.run(3, &mut show);
    let before = stage.place("Row 3");
    stage.input.scroll = -2.0;
    stage.point([300.0, 250.0], &mut show);
    stage.press([575.0, 300.0], &mut show);
    stage.run(2, &mut show);
    assert_eq!(stage.place("Row 3"), before);
}

#[test]
fn only_the_inner_of_two_lists_scrolls() {
    let mut stage = Stage::new();
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("menu", Place::At([100.0, 100.0]), 500.0, |ui| {
            ui.scroll("outer", 400.0, |ui| {
                ui.button("First");
                ui.scroll("inner", 200.0, |ui| {
                    for index in 0..20 {
                        ui.button(&format!("Row {index}"));
                    }
                });
                for index in 0..20 {
                    ui.button(&format!("Other {index}"));
                }
            });
        });
    };
    stage.run(3, &mut show);
    let (first, row) = (stage.place("First"), stage.place("Row 1"));
    stage.point(row, &mut show);
    stage.input.scroll = -1.0;
    stage.run(2, &mut show);
    assert_eq!(stage.place("First"), first);
    assert!(stage.place("Row 1")[1] < row[1] - 30.0 || !stage.shows("Row 1"));
}

#[test]
fn a_finger_drags_a_list_and_throws_it() {
    let (mut stage, picked) = (Stage::new(), Cell::new(0));
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("menu", Place::At([100.0, 100.0]), 500.0, |ui| {
            ui.scroll("list", 300.0, |ui| {
                for index in 0..60 {
                    if ui.button(&format!("Row {index}")) {
                        picked.set(picked.get() + 1);
                    }
                }
            });
        });
    };
    stage.run(3, &mut show);
    stage.input.finger = true;
    let start = stage.place("Row 5");
    stage.press(start, &mut show);
    for step in 1..=19 {
        stage.point([start[0], start[1] - step as f32 * 8.0], &mut show);
    }
    let moved = start[1] - stage.place("Row 5")[1];
    assert!((140.0..=160.0).contains(&moved), "{moved}");
    stage.release(&mut show);
    assert_eq!(picked.get(), 0);
    let before = stage.place("Row 9")[1];
    stage.input.pointer = None;
    stage.run(5, &mut show);
    assert!(stage.place("Row 9")[1] < before - 10.0);
    stage.run(200, &mut show);
    assert!(stage.memory.is_settled());
    let place = stage
        .memory
        .seen()
        .iter()
        .find(|seen| seen.role == Role::Button && seen.shown[3] > 30.0);
    let place = place.expect("a row").place;
    stage.click([place[0] + 20.0, place[1] + 20.0], &mut show);
    assert_eq!(picked.get(), 1);
}

#[test]
fn a_finger_that_scrolls_does_not_move_a_slider() {
    let (mut stage, value) = (Stage::new(), Cell::new(0.5));
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("menu", Place::At([100.0, 100.0]), 500.0, |ui| {
            ui.scroll("list", 200.0, |ui| {
                let mut now = value.get();
                ui.slider("Volume", &mut now, &Slide::default());
                value.set(now);
                for index in 0..20 {
                    ui.button(&format!("Row {index}"));
                }
            });
        });
    };
    stage.run(3, &mut show);
    stage.input.finger = true;
    let [left, top, width, height] = stage.widget("Volume");
    let start = [left + width * 0.8, top + height * 0.5];
    stage.press(start, &mut show);
    stage.point([start[0], start[1] - 12.0], &mut show);
    stage.point([start[0], start[1] - 30.0], &mut show);
    stage.release(&mut show);
    assert_eq!(value.get(), 0.5);
    stage.run(200, &mut show);
    stage.input.scroll = 100.0;
    stage.point(start, &mut show);
    stage.run(3, &mut show);
    stage.press(start, &mut show);
    for step in 1..5 {
        stage.point([start[0] - step as f32 * 10.0, start[1]], &mut show);
    }
    stage.release(&mut show);
    assert!(value.get() > 0.5, "{}", value.get());
}

#[test]
fn hints_belong_to_what_they_follow() {
    let mut stage = Stage::new();
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("menu", Place::Middle, 500.0, |ui| {
            ui.button("Play");
            ui.label("Info");
            ui.tip("about info");
            ui.enabled(false, |ui| {
                ui.button("Locked");
                ui.tip("why locked");
            });
            ui.button("Last");
            ui.tip("about last");
        });
    };
    stage.run(3, &mut show);
    for (name, hint) in [
        ("Info", "about info"),
        ("Locked", "why locked"),
        ("Last", "about last"),
    ] {
        stage.point(stage.place(name), &mut show);
        stage.run(40, &mut show);
        assert!(stage.shows(hint), "{hint}");
    }
    stage.point(stage.place("Play"), &mut show);
    stage.run(40, &mut show);
    assert!(!stage.shows("about info"));
    stage.memory.focus("menu", "Last");
    stage.run(40, &mut show);
    assert!(stage.shows("about last"));
}

#[test]
fn a_field_tells_of_changes_and_escape_undoes_them() {
    let (mut stage, name) = (Stage::new(), RefCell::new(String::from("Abc")));
    let (changed, done, accepted) = (Cell::new(0), Cell::new(0), Cell::new(0));
    let closed = Cell::new(false);
    let count = |cell: &Cell<i32>, happened: bool| cell.set(cell.get() + i32::from(happened));
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("menu", Place::Middle, 500.0, |ui| {
            count(&changed, ui.field("Name", &mut name.borrow_mut(), 9));
            count(&done, ui.finished());
            count(&accepted, ui.accepted());
            ui.button("Other");
            closed.set(closed.get() || ui.back());
        });
    };
    stage.run(3, &mut show);
    stage.click(stage.place("Abc"), &mut show);
    stage.edit(Edit::Move(thrust_ui::Step::End), &mut show);
    stage.write("de", &mut show);
    assert_eq!((name.borrow().as_str(), changed.get()), ("Abcde", 1));
    stage.edit(Edit::Undo, &mut show);
    assert_eq!(name.borrow().as_str(), "Abc");
    stage.edit(Edit::Redo, &mut show);
    assert_eq!(name.borrow().as_str(), "Abcde");
    stage.back(&mut show);
    assert_eq!(
        (name.borrow().as_str(), done.get(), closed.get()),
        ("Abc", 1, false)
    );
    assert!(!stage.memory.takes_text());
    stage.click(stage.place("Abc"), &mut show);
    stage.write("!", &mut show);
    stage.accept(&mut show);
    assert_eq!((done.get(), accepted.get()), (2, 1));
    stage.run(30, &mut show);
    stage.click(stage.place("Name"), &mut show);
    stage.click(stage.place("Other"), &mut show);
    assert_eq!((done.get(), accepted.get()), (3, 1));
    stage.back(&mut show);
    assert!(closed.get());
}

#[test]
fn a_panel_higher_than_the_screen_scrolls() {
    let (mut stage, last) = (Stage::new(), Cell::new(false));
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("menu", Place::Middle, 500.0, |ui| {
            for index in 0..40 {
                last.set(ui.button(&format!("Row {index}")) || last.get());
            }
        });
    };
    stage.run(3, &mut show);
    assert!(stage.shows("Row 0") && !stage.shows("Row 39"));
    stage.point([SIZE[0] * 0.5, 500.0], &mut show);
    stage.input.scroll = -100.0;
    stage.run(2, &mut show);
    assert!(stage.shows("Row 39"));
    stage.click(stage.place("Row 39"), &mut show);
    assert!(last.get());
}

#[test]
fn many_rows_of_one_name_stay_apart_and_cheap() {
    let (mut stage, picked) = (Stage::new(), Cell::new(None));
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("menu", Place::At([10.0, 10.0]), 500.0, |ui| {
            ui.scroll("list", 300.0, |ui| {
                for index in 0..5000 {
                    ui.enabled(index != 1, |ui| {
                        if ui.button("Delete") {
                            picked.set(Some(index));
                        }
                    });
                }
            });
        });
    };
    let start = std::time::Instant::now();
    stage.run(10, &mut show);
    assert!(start.elapsed().as_secs_f32() < 5.0);
    stage.click([60.0, 30.0 + 48.0 * 3.0 + 20.0], &mut show);
    assert_eq!(picked.get(), Some(3));
}

#[test]
fn text_at_rest_is_measured_once() {
    let mut stage = Stage::new();
    let text = "A long page of help with quite usual words in it. ".repeat(100);
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("menu", Place::Middle, 500.0, |ui| {
            ui.title("A title that is far too long for the panel it stands in");
            ui.scroll("page", 400.0, |ui| ui.text(&text));
        });
    };
    stage.run(4, &mut show);
    assert_eq!(stage.notes.widths, 0);
    assert!(stage.notes.texts.len() < 30);
}

#[test]
fn tab_walks_through_the_widgets_in_order() {
    let (mut stage, last) = (Stage::new(), Cell::new(""));
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("menu", Place::Middle, 500.0, |ui| {
            for name in ["A", "B", "C"] {
                if ui.button(name) {
                    last.set(name);
                }
            }
        });
    };
    stage.run(3, &mut show);
    for (tab, name) in [(1, "A"), (1, "B"), (1, "C"), (1, "A"), (-1, "C")] {
        stage.input.tab = tab;
        stage.run(1, &mut show);
        stage.accept(&mut show);
        assert_eq!(last.get(), name);
    }
}

#[test]
fn looks_follow_density_fingers_and_safe_edges() {
    let phone = Screen {
        size: [1080.0, 2400.0],
        density: 2.625,
        finger: true,
        inset: [0.0, 90.0, 0.0, 60.0],
        ..Screen::default()
    };
    let look = Look::for_screen(&phone);
    assert!(look.row * look.scale / phone.density >= 40.0);
    let mut stage = Stage::new();
    stage.look = Look {
        inset: [0.0, 90.0, 0.0, 60.0],
        ..Look::default()
    };
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("high", Place::TopLeft, 300.0, |ui| {
            ui.button("Up");
        });
        ui.panel("low", Place::BottomRight, 300.0, |ui| {
            ui.button("Down");
        });
    };
    stage.run(3, &mut show);
    let (high, low) = (stage.widget("high"), stage.widget("low"));
    assert_eq!((high[1], low[1] + low[3]), (110.0, SIZE[1] - 80.0));
    let wide = Screen {
        size: [5120.0, 1440.0],
        widest: 21.0 / 9.0,
        ..Screen::default()
    };
    assert_eq!(Look::for_screen(&wide).inset, [880.0, 0.0, 880.0, 0.0]);
}

#[test]
fn a_word_in_the_making_is_shown_in_its_place_and_not_kept() {
    let (mut stage, name, long) = (
        Stage::new(),
        RefCell::new(String::from("ab")),
        RefCell::new(String::from("one two")),
    );
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("menu", Place::Middle, 500.0, |ui| {
            ui.field("Name", &mut name.borrow_mut(), 9);
            ui.area("Story", &mut long.borrow_mut(), 200.0, 99);
        });
    };
    stage.run(3, &mut show);
    assert_eq!(stage.memory.writing_at(), None);
    for (shown, whole) in [("ab", "a你好b"), ("one two", "o你好ne two")] {
        stage.click(stage.place(shown), &mut show);
        stage.edit(Edit::Move(thrust_ui::Step::Home), &mut show);
        stage.edit(Edit::Move(thrust_ui::Step::Right), &mut show);
        let before = stage.memory.writing_at().unwrap();
        stage.input.composing.push_str("你好");
        stage.run(1, &mut show);
        assert!(stage.shows(whole), "{:?}", stage.notes.texts);
        let after = stage.memory.writing_at().unwrap();
        assert!(after[0] > before[0] && after[1] == before[1]);
        stage.run(1, &mut show);
        assert!(stage.shows(shown));
    }
    assert_eq!(
        (name.borrow().as_str(), long.borrow().as_str()),
        ("ab", "one two")
    );
    stage.write("你", &mut show);
    assert_eq!(long.borrow().as_str(), "o你ne two");
}
