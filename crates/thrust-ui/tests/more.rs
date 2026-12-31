mod support;

use std::cell::{Cell, RefCell};
use support::{SIZE, Stage};
use thrust_ui::{
    Ask, Column, Curve, Dot, Edit, Finger, Menu, Part, PictureId, Place, Rows, SCREENS, Sign, Slot, Sort, Ui,
    prove,
};

const ASK: Ask<'_> = Ask {
    title: "Leave?",
    text: "What is not saved is lost.",
    yes: "Leave",
    no: "Stay",
    danger: true,
};

#[test]
fn a_question_covers_the_menu_and_starts_on_no() {
    let (mut stage, answer, under) = (Stage::new(), Cell::new(None), Cell::new(0));
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("menu", Place::TopLeft, 300.0, |ui| {
            under.set(under.get() + i32::from(ui.button("Play")));
        });
        answer.set(ui.ask(&ASK).or(answer.get()));
    };
    stage.run(4, &mut show);
    stage.click_on("Play", &mut show);
    assert_eq!((under.get(), answer.get()), (0, None));
    stage.click_on("Leave", &mut show);
    assert_eq!(answer.take(), Some(true));
    stage.back(&mut show);
    assert_eq!(answer.take(), Some(false));
    let mut stage = Stage::new();
    stage.memory.wants_keys();
    stage.run(4, &mut show);
    stage.accept(&mut show);
    assert_eq!(answer.take(), Some(false));
}

#[test]
fn a_waiting_binding_keeps_the_keys_from_the_menu() {
    let (mut stage, waiting, clicks) = (Stage::new(), Cell::new(false), Cell::new(0));
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("menu", Place::Top, 500.0, |ui| {
            let word = waiting.get().then_some("Press a key");
            if ui.binding("Jump", &[Sign::Key("Space")], word) {
                waiting.set(true);
            }
            clicks.set(clicks.get() + i32::from(ui.button("Back")));
        });
    };
    stage.run(3, &mut show);
    assert!(stage.shows("Space"));
    stage.click_on("Jump", &mut show);
    stage.run(2, &mut show);
    assert!(stage.shows("Press a key"));
    stage.memory.focus("menu", "Back");
    stage.run(1, &mut show);
    stage.accept(&mut show);
    assert_eq!(clicks.get(), 0);
    waiting.set(false);
    stage.run(2, &mut show);
    stage.accept(&mut show);
    assert_eq!(clicks.get(), 1);
}

#[test]
#[cfg(feature = "window")]
fn keys_are_bound_from_the_menu() {
    use thrust_platform::{Action, Actions, Input, Key, Slot};
    let actions = RefCell::new(Actions::new(&[Action::new("jump").key(Key::Up)]));
    let mut stage = Stage::new();
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("menu", Place::Top, 500.0, |ui| {
            ui.bind("Jump", &mut actions.borrow_mut(), 0, Slot::Key(0), "…");
        });
    };
    stage.run(3, &mut show);
    assert!(stage.shows("Space"));
    stage.click_on("Jump", &mut show);
    let mut input = Input::default();
    actions.borrow_mut().update(&input, 0.1);
    input.set(Key::G, true);
    actions.borrow_mut().update(&input, 0.1);
    stage.run(2, &mut show);
    assert!(stage.shows("G") && !stage.shows("Space"));
    let action = actions.borrow().list()[0];
    assert_eq!(Sign::of(&input, &action), Some(Sign::Key("G")));
}

#[test]
fn rich_text_breaks_and_shows_keys_and_colours() {
    let mut stage = Stage::new();
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("menu", Place::Top, 260.0, |ui| {
            ui.rich("Press [key:E] to [accent]open the old door[/] with [pic:3]");
            ui.hints(&[(Sign::Round("A", [9; 4]), "Take"), (Sign::Key("Esc"), "Back")]);
        });
    };
    stage.run(3, &mut show);
    let rows = |text: &str| stage.place(text)[1];
    assert!(stage.shows("E") && rows("door") > rows("Press"));
    assert_eq!(stage.notes.pictures[0].id, PictureId(3));
    assert!(stage.shows("Take") && stage.shows("Esc"));
}

#[test]
fn two_fingers_steer_and_press_at_once() {
    let (mut stage, seen) = (Stage::new(), RefCell::new(([0.0; 2], 0, 0)));
    let mut show = |ui: &mut Ui<'_>| {
        let mut seen = seen.borrow_mut();
        seen.0 = ui.stick("walk", [0.0, 800.0, 200.0, 200.0]);
        let touch = ui.round_button("Jump", [1100.0, 900.0, 100.0, 100.0]);
        seen.1 += i32::from(touch.pressed);
        seen.2 += i32::from(touch.clicked);
    };
    let fingers = [[100.0, 900.0, 300.0, 900.0], [1150.0, 950.0, 1150.0, 950.0]];
    let fingers = fingers.map(|[x, y, to, down]| Finger {
        start: [x, y],
        place: [to, down],
    });
    for _ in 0..3 {
        stage.input.fingers = fingers.to_vec();
        stage.run(1, &mut show);
    }
    assert_eq!(*seen.borrow(), ([1.0, 0.0], 1, 0));
    stage.input.fingers = fingers[..1].to_vec();
    stage.run(1, &mut show);
    assert_eq!(*seen.borrow(), ([1.0, 0.0], 1, 1));
    stage.run(1, &mut show);
    assert_eq!(seen.borrow().0, [0.0; 2]);
    stage.press([100.0, 900.0], &mut show);
    stage.point([100.0, 865.0], &mut show);
    assert!((seen.borrow().0[1] + 0.5).abs() < 0.01 && stage.memory.takes_pointer());
}

#[test]
fn a_wheel_is_chosen_by_direction() {
    let (mut stage, chosen, tilt) = (Stage::new(), Cell::new(None), Cell::new([0.0; 2]));
    let mut show =
        |ui: &mut Ui<'_>| chosen.set(ui.wheel(&["Up", "Right", "Down", "Left"], 200.0, tilt.get()));
    let middle = [SIZE[0] * 0.5, SIZE[1] * 0.5];
    stage.point(middle, &mut show);
    assert_eq!(chosen.get(), None);
    stage.point([middle[0] + 150.0, middle[1]], &mut show);
    assert_eq!(chosen.get(), Some(1));
    tilt.set([-0.1, 0.9]);
    stage.run(1, &mut show);
    assert_eq!(chosen.get(), Some(2));
}

#[test]
fn a_marker_stays_on_the_screen() {
    let mut stage = Stage::new();
    let seen = RefCell::new(Vec::new());
    let mut show = |ui: &mut Ui<'_>| {
        let mut seen = seen.borrow_mut();
        seen.clear();
        for (at, ahead) in [
            ([600.0, 500.0], true),
            ([9000.0, 500.0], true),
            ([640.0, 540.0], false),
        ] {
            seen.push(ui.marker("Camp", at, ahead, [255; 4]));
        }
    };
    stage.run(1, &mut show);
    assert_eq!(*seen.borrow(), [true, false, false]);
    for tile in &stage.notes.tiles {
        let [left, top, width, height] = tile.place;
        assert!(left >= 0.0 && top >= 0.0 && left + width <= SIZE[0] && top + height <= SIZE[1]);
    }
}

#[test]
fn a_table_sorts_chooses_and_builds_only_what_is_seen() {
    let state = RefCell::new((
        Rows {
            count: 5000,
            ..Rows::default()
        },
        0,
    ));
    let mut stage = Stage::new();
    let columns = [("Name", Part::Share(1.0)), ("Size", Part::Fixed(120.0))];
    let columns = columns.map(|(name, part)| Column { name, part });
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("menu", Place::Top, 600.0, |ui| {
            let (rows, built) = &mut *state.borrow_mut();
            *built = 0;
            ui.table("files", 400.0, &columns, rows, |ui, row, column| {
                *built += 1;
                ui.cell(["file", "size"][column]);
                let _ = row;
            });
        });
    };
    stage.run(3, &mut show);
    assert!((10..60).contains(&state.borrow().1), "{}", state.borrow().1);
    stage.click_on("Size", &mut show);
    assert_eq!(
        state.borrow().0.sort,
        Sort {
            column: 1,
            down: false
        }
    );
    stage.click_on("Size", &mut show);
    assert_eq!(
        state.borrow().0.sort,
        Sort {
            column: 1,
            down: true
        }
    );
    let [left, top, _, height] = stage.widget("Name");
    stage.click([left + 20.0, top + height * 2.6], &mut show);
    assert_eq!(state.borrow().0.chosen, Some(1));
}

#[test]
fn branches_open_by_their_sign_and_by_keys() {
    let (mut stage, clicks) = (Stage::new(), Cell::new(0));
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("menu", Place::Top, 500.0, |ui| {
            let touch = ui.branch(
                "World",
                false,
                Some(&mut |ui: &mut Ui<'_>| {
                    ui.branch("Lamp", true, None);
                }),
            );
            clicks.set(clicks.get() + i32::from(touch.clicked));
        });
    };
    stage.run(3, &mut show);
    let [left, top, _, height] = stage.widget("World");
    stage.click([left + 5.0, top + height * 0.5], &mut show);
    stage.run(2, &mut show);
    assert!(stage.shows("Lamp") && clicks.get() == 0);
    stage.click_on("World", &mut show);
    assert!(stage.shows("Lamp") && clicks.get() == 1);
    stage.memory.focus("menu", "World");
    stage.run(1, &mut show);
    stage.step([-1, 0], &mut show);
    stage.run(1, &mut show);
    assert!(!stage.shows("Lamp"));
}

#[test]
fn a_graph_draws_curves_and_tells_values() {
    let mut stage = Stage::new();
    let values: Vec<f32> = (0..100).map(|index| index as f32).collect();
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("menu", Place::Top, 600.0, |ui| {
            let color = [1, 2, 3, 255];
            let curves = [Curve {
                name: "Frames",
                values: &values,
                color,
            }];
            ui.graph(200.0, 0.0..=100.0, &curves);
            ui.graph(100.0, 0.0..=1.0, &[]);
        });
    };
    stage.run(3, &mut show);
    assert!(stage.shows("Frames") && stage.shows("75") && stage.shows("0.25"));
    let own = stage
        .notes
        .tiles
        .iter()
        .filter(|tile| tile.color == [1, 2, 3, 255]);
    let curve: Vec<_> = own.skip(1).map(|tile| tile.place).collect();
    assert!(curve.len() > 100 && curve[0][1] > curve[curve.len() - 1][1]);
    let [x, y, ..] = curve[curve.len() / 2];
    let before = stage.notes.texts.len();
    stage.point([x, y], &mut show);
    assert_eq!(stage.notes.texts.len(), before + 1);
}

#[test]
fn a_menu_bar_shows_keys_and_a_list_is_searched() {
    let (mut stage, taken) = (Stage::new(), Cell::new(None));
    let menus = [
        Menu {
            name: "File",
            items: &["Open\tCtrl+O", "Save\tCtrl+S"],
        },
        Menu {
            name: "Edit",
            items: &["Undo", "Redo", "Repeat"],
        },
    ];
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("menu", Place::Top, 600.0, |ui| {
            taken.set(ui.menu_bar(&menus).or(taken.get()));
            if ui.shortcut('s') {
                taken.set(Some([0, 1]));
            }
        });
    };
    stage.run(3, &mut show);
    stage.click_on("File", &mut show);
    stage.run(3, &mut show);
    assert!(stage.shows("Ctrl+O"));
    stage.click_on("Save", &mut show);
    stage.run(2, &mut show);
    assert_eq!(taken.take(), Some([0, 1]));
    stage.click_on("Edit", &mut show);
    stage.run(3, &mut show);
    stage.write("REP", &mut show);
    stage.run(3, &mut show);
    assert!(!stage.shows("Undo") && stage.shows("Repeat"));
    stage.accept(&mut show);
    stage.run(2, &mut show);
    assert_eq!(taken.take(), Some([1, 2]));
    stage.input.shortcuts.push('s');
    stage.run(1, &mut show);
    assert_eq!(taken.take(), Some([0, 1]));
}

fn wide(ui: &mut Ui<'_>) {
    ui.panel("menu", Place::Top, 400.0, |ui| {
        ui.sideways("tiles", 80.0, 1200.0, |ui| {
            ui.row(&[1.0; 8], |ui, index| {
                ui.button(&format!("Tile {index}"));
            });
        });
    });
}

#[test]
fn a_wide_row_moves_by_wheel_finger_and_keys() {
    let left = |stage: &Stage| {
        let seen = stage.memory.seen().iter();
        seen.clone().find(|seen| seen.name == "Tile 0").unwrap().place[0]
    };
    for way in 0..3 {
        let mut stage = Stage::new();
        let mut show = wide;
        stage.run(3, &mut show);
        let start = left(&stage);
        let [x, y] = stage.place("Tile 1");
        match way {
            0 => {
                stage.input.pointer = Some([x, y]);
                stage.run(1, &mut show);
                (stage.input.scroll, stage.input.shift) = (-1.0, true);
                stage.run(1, &mut show);
            }
            1 => {
                stage.input.finger = true;
                stage.press([x, y], &mut show);
                stage.point([x - 60.0, y], &mut show);
                stage.point([x - 90.0, y], &mut show);
            }
            _ => {
                for _ in 0..7 {
                    stage.step([1, 0], &mut show);
                    stage.run(2, &mut show);
                }
                assert!(stage.memory.find("Tile 6").unwrap().shown[2] > 60.0);
            }
        }
        assert!(left(&stage) < start - 25.0, "way {way} {} {start}", left(&stage));
    }
}

#[test]
fn letters_are_put_together_without_a_keyboard() {
    let (mut stage, state) = (Stage::new(), RefCell::new((String::new(), false)));
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("menu", Place::Bottom, 600.0, |ui| {
            let (text, done) = &mut *state.borrow_mut();
            *done |= ui.letters_board(text, &["qwe", "asd"], 3, ["Erase", "Space", "Done"]);
        });
    };
    stage.run(3, &mut show);
    for key in ["w", "a", "Erase", "Space", "d", "e", "Done"] {
        stage.click_on(key, &mut show);
    }
    assert_eq!(*state.borrow(), ("w d".to_owned(), true));
}

#[test]
fn new_widgets_are_clean_on_every_screen() {
    let faults = prove(SCREENS, |ui| {
        ui.panel("menu", Place::Middle, 640.0, |ui| {
            ui.menu_bar(&[
                Menu {
                    name: "File",
                    items: &["Open"],
                },
                Menu {
                    name: "Edit",
                    items: &["Undo"],
                },
            ]);
            ui.rich("Press [key:E] to [accent]open[/] the door, then go through it.");
            ui.binding(
                "Jump",
                &[Sign::Key("Space"), Sign::Round("A", [90, 90, 90, 255])],
                None,
            );
            ui.hints(&[(Sign::Key("E"), "Take"), (Sign::Key("Esc"), "Back")]);
            let curve = Curve {
                name: "Speed",
                values: &[0.1, 0.7, 0.3],
                color: [255; 4],
            };
            ui.graph(120.0, 0.0..=1.0, &[curve]);
            ui.map(
                120.0,
                None,
                [0.0, 0.0, 1.0, 1.0],
                &[Dot {
                    at: [0.5, 0.5],
                    size: 8.0,
                    color: [255; 4],
                }],
            );
            ui.slot(
                "sword",
                &Slot {
                    wait: 0.5,
                    side: 64.0,
                    ..Slot::default()
                },
            );
        });
    });
    assert!(
        faults.is_empty(),
        "{}",
        faults
            .iter()
            .take(9)
            .map(|fault| format!("{fault}\n"))
            .collect::<String>()
    );
    let faults = prove(SCREENS, |ui| {
        ui.ask(&ASK);
    });
    assert!(
        faults.is_empty(),
        "{}",
        faults
            .iter()
            .take(9)
            .map(|fault| format!("{fault}\n"))
            .collect::<String>()
    );
}

#[test]
fn kept_edits_do_not_reach_a_closed_list() {
    let mut stage = Stage::new();
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("menu", Place::Top, 400.0, |ui| {
            ui.menu_button("Orders", &["Go", "Stay"]);
        });
    };
    stage.run(3, &mut show);
    stage.edit(Edit::Write('x'), &mut show);
    stage.click_on("Orders", &mut show);
    stage.run(3, &mut show);
    assert!(stage.shows("Go") && stage.shows("Stay"));
}
