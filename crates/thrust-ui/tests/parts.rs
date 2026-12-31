mod support;

use std::cell::{Cell, RefCell};
use support::{SIZE, Stage};
use thrust_ui::{
    Align, Edit, Flaw, Kind, Nine, Node, Number, Paint, Part, PictureId, Place, Role, SCREENS, Slide, Slot,
    Step, Tone, Tree, Ui, prove,
};

#[test]
fn a_long_choice_opens_a_list_by_mouse_and_keys() {
    let (mut stage, value) = (Stage::new(), Cell::new(1));
    let names: Vec<String> = (0..40).map(|index| format!("Size {index}")).collect();
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("menu", Place::Bottom, 500.0, |ui| {
            let mut now = value.get();
            ui.pick("Resolution", &mut now, &names);
            value.set(now);
            ui.button("Under");
        });
    };
    stage.run(3, &mut show);
    stage.click_on("Resolution", &mut show);
    stage.run(3, &mut show);
    assert!(stage.shows("Size 2") && stage.memory.takes_pointer());
    stage.click(stage.place("Size 3"), &mut show);
    stage.run(3, &mut show);
    assert_eq!((value.get(), stage.shows("Size 4")), (3, false));
    stage.memory.focus("menu", "Resolution");
    stage.run(1, &mut show);
    stage.accept(&mut show);
    stage.run(3, &mut show);
    stage.step([0, 1], &mut show);
    stage.accept(&mut show);
    stage.run(3, &mut show);
    assert_eq!(value.get(), 4);
    stage.accept(&mut show);
    stage.run(3, &mut show);
    stage.back(&mut show);
    stage.run(2, &mut show);
    assert_eq!((value.get(), stage.shows("Size 5")), (4, false));
    stage.click_on("Resolution", &mut show);
    stage.run(3, &mut show);
    stage.click([5.0, 5.0], &mut show);
    stage.run(2, &mut show);
    assert_eq!((value.get(), stage.shows("Size 5")), (4, false));
}

#[test]
fn the_other_button_and_a_long_press_open_a_menu() {
    for finger in [false, true] {
        let (mut stage, chosen, clicks) = (Stage::new(), Cell::new(None), Cell::new(0));
        let mut show = |ui: &mut Ui<'_>| {
            ui.panel("menu", Place::Middle, 500.0, |ui| {
                clicks.set(clicks.get() + i32::from(ui.button("File")));
                chosen.set(ui.menu(&["Open", "Erase"]).or(chosen.get()));
            });
        };
        stage.run(3, &mut show);
        stage.input.finger = finger;
        let place = stage.place("File");
        if finger {
            stage.press(place, &mut show);
            stage.run(40, &mut show);
            stage.release(&mut show);
        } else {
            stage.point(place, &mut show);
            stage.input.second = true;
            stage.run(1, &mut show);
            stage.input.second = false;
        }
        stage.run(3, &mut show);
        stage.click(stage.place("Erase"), &mut show);
        stage.run(2, &mut show);
        assert_eq!((chosen.get(), clicks.get()), (Some(1), 0));
    }
}

#[test]
fn numbers_are_typed_dragged_and_stepped() {
    let (mut stage, value) = (Stage::new(), Cell::new(2.0));
    let number = Number {
        range: 0.0..=50.0,
        step: 0.5,
        decimals: 1,
        unit: " m",
    };
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("menu", Place::Middle, 500.0, |ui| {
            let mut now = value.get();
            ui.number("Height", &mut now, &number);
            value.set(now);
            ui.button("Other");
        });
    };
    stage.run(3, &mut show);
    stage.click(stage.place("2.0 m"), &mut show);
    stage.write("12,5", &mut show);
    assert_eq!(value.get(), 2.0);
    stage.accept(&mut show);
    assert_eq!(value.get(), 12.5);
    stage.run(30, &mut show);
    stage.click(stage.place("12.5 m"), &mut show);
    stage.write("99", &mut show);
    stage.click(stage.place("Other"), &mut show);
    assert_eq!(value.get(), 50.0);
    stage.run(30, &mut show);
    stage.click(stage.place("50.0 m"), &mut show);
    stage.write("7", &mut show);
    stage.back(&mut show);
    assert_eq!(value.get(), 50.0);
    stage.run(30, &mut show);
    let start = stage.place("50.0 m");
    stage.press(start, &mut show);
    stage.point([start[0] - 24.0, start[1]], &mut show);
    stage.release(&mut show);
    assert_eq!((value.get(), stage.memory.takes_text()), (48.0, false));
    stage.memory.focus("menu", "Height");
    stage.run(1, &mut show);
    stage.step([1, 0], &mut show);
    assert_eq!(value.get(), 48.5);
}

#[test]
fn an_area_holds_many_lines() {
    let (mut stage, text) = (Stage::new(), RefCell::new(String::from("first line\nsecond")));
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("menu", Place::Middle, 500.0, |ui| {
            ui.area("Notes", &mut text.borrow_mut(), 120.0, 500);
        });
    };
    stage.run(3, &mut show);
    stage.click(stage.place("second"), &mut show);
    stage.edit(Edit::Move(Step::Up), &mut show);
    stage.write(">", &mut show);
    assert_eq!(text.borrow().as_str(), ">first line\nsecond");
    stage.edit(Edit::Move(Step::Down), &mut show);
    stage.write("<", &mut show);
    assert_eq!(text.borrow().as_str(), ">first line\ns<econd");
    stage.edit(Edit::Move(Step::End), &mut show);
    for _ in 0..12 {
        stage.accept(&mut show);
    }
    stage.write("last", &mut show);
    stage.run(3, &mut show);
    assert!(stage.shows("last") && !stage.shows(">first line"));
    stage.edit(Edit::Undo, &mut show);
    assert!(!text.borrow().contains("last"));
}

#[test]
fn things_are_dragged_from_slot_to_slot() {
    let (mut stage, items) = (Stage::new(), RefCell::new([Some(7_u32), None, Some(9)]));
    let clicks = Cell::new(0);
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("bag", Place::Middle, 500.0, |ui| {
            ui.tiles(3, 64.0, |ui, index| {
                let mut items = items.borrow_mut();
                let slot = Slot {
                    picture: items[index].map(PictureId),
                    count: 3,
                    ..Slot::default()
                };
                let touch = ui.slot(["one", "two", "three"][index], &slot);
                clicks.set(clicks.get() + i32::from(touch.clicked));
                if let Some(from) = ui.dropped() {
                    items.swap(from as usize, index);
                }
                if let Some(item) = items[index] {
                    ui.drag(index as u64, Some(PictureId(item)));
                }
            });
        });
    };
    stage.run(3, &mut show);
    assert_eq!(stage.notes.pictures.len(), 2);
    let middle = |place: [f32; 4]| [place[0] + 32.0, place[1] + 32.0];
    let (one, two) = (middle(stage.widget("one")), middle(stage.widget("two")));
    stage.press(one, &mut show);
    stage.point([one[0] + 20.0, one[1]], &mut show);
    stage.point(two, &mut show);
    assert_eq!(stage.notes.pictures.len(), 3);
    stage.release(&mut show);
    assert_eq!((*items.borrow(), clicks.get()), ([None, Some(7), Some(9)], 0));
    stage.run(2, &mut show);
    stage.click(two, &mut show);
    assert_eq!(clicks.get(), 1);
}

#[test]
fn a_huge_list_builds_only_what_is_seen() {
    let (mut stage, built, picked) = (Stage::new(), Cell::new(0), Cell::new(0));
    let mut show = |ui: &mut Ui<'_>| {
        built.set(0);
        ui.panel("menu", Place::Middle, 500.0, |ui| {
            ui.list("all", 400.0, [100_000, 40], |ui, index| {
                built.set(built.get() + 1);
                if ui.button(&format!("Row {index}")) {
                    picked.set(index);
                }
            });
        });
    };
    stage.run(4, &mut show);
    assert!(built.get() < 16, "{}", built.get());
    stage.memory.wants_keys();
    for _ in 0..30 {
        stage.step([0, 1], &mut show);
        stage.run(1, &mut show);
    }
    stage.accept(&mut show);
    assert!((29..=31).contains(&picked.get()), "{}", picked.get());
    stage.point([SIZE[0] * 0.5, SIZE[1] * 0.5], &mut show);
    stage.input.scroll = -1e9;
    stage.run(2, &mut show);
    assert!(stage.shows("Row 99999") && built.get() < 16);
}

#[test]
fn a_journal_stays_at_its_end() {
    let (mut stage, lines) = (Stage::new(), Cell::new(5));
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("menu", Place::Middle, 500.0, |ui| {
            ui.journal("log", 200.0, |ui| {
                for index in 0..lines.get() {
                    ui.label(&format!("Line {index}"));
                }
            });
        });
    };
    stage.run(3, &mut show);
    for count in [10, 30, 31] {
        lines.set(count);
        stage.run(3, &mut show);
        assert!(stage.shows(&format!("Line {}", count - 1)), "{count}");
    }
    stage.point([SIZE[0] * 0.5, SIZE[1] * 0.5], &mut show);
    stage.input.scroll = 100.0;
    stage.run(1, &mut show);
    lines.set(60);
    stage.run(3, &mut show);
    assert!(stage.shows("Line 0"));
}

#[test]
fn columns_grids_and_styles_keep_their_measure() {
    let mut stage = Stage::new();
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("menu", Place::TopLeft, 500.0, |ui| {
            ui.columns(&[Part::Fixed(100.0), Part::Share(1.0)], |ui, index| {
                ui.button(["Fixed", "Shared"][index]);
            });
            ui.grid(5, 2, |ui, index| {
                ui.button(&format!("Cell {index}"));
            });
            ui.aligned(120.0, Align::End, |ui| {
                ui.button_in("Erase", Tone::Danger);
            });
            ui.styled(
                |look| look.row = 80.0,
                |ui| {
                    ui.button("High");
                },
            );
            ui.button("Usual");
        });
    };
    stage.run(3, &mut show);
    assert_eq!(stage.widget("Fixed")[2], 100.0);
    assert_eq!(stage.widget("Shared")[2], 352.0);
    let (first, last) = (stage.widget("Cell 1"), stage.widget("Cell 4"));
    assert_eq!((first[2], last[1] - first[1]), (226.0, 96.0));
    let erase = stage.widget("Erase");
    assert_eq!((erase[0] + erase[2], erase[2]), (500.0, 120.0));
    assert_eq!((stage.widget("High")[3], stage.widget("Usual")[3]), (80.0, 40.0));
}

#[test]
fn a_skin_draws_nine_parts_that_fill_the_panel() {
    let mut stage = Stage::new();
    stage.look.skin.panel = Some(Nine {
        picture: PictureId(4),
        size: [32.0, 32.0],
        corner: 8.0,
        shown: 12.0,
        tint: [255; 4],
    });
    let mut show = |ui: &mut Ui<'_>| ui.panel("menu", Place::TopLeft, 300.0, |ui| ui.label("x"));
    stage.run(3, &mut show);
    let parts = &stage.notes.pictures;
    let area: f32 = parts.iter().map(|part| part.place[2] * part.place[3]).sum();
    let panel = stage.memory.seen().iter().find(|seen| seen.role == Role::Panel);
    let [_, _, width, height] = panel.expect("panel").place;
    assert_eq!((parts.len(), area), (9, width * height));
    assert_eq!(parts[0].source, [0.0, 0.0, 0.25, 0.25]);
}

#[test]
fn a_window_is_moved_and_closed() {
    let (mut stage, open) = (Stage::new(), Cell::new(true));
    let mut show = |ui: &mut Ui<'_>| {
        if open.get() && ui.window("Tools", [100.0, 100.0], 300.0, |ui| ui.label("inside")) {
            open.set(false);
        }
    };
    stage.run(3, &mut show);
    let before = stage.widget("Tools");
    stage.press(stage.place("Tools"), &mut show);
    let [x, y] = stage.place("Tools");
    stage.point([x + 50.0, y + 30.0], &mut show);
    stage.release(&mut show);
    stage.run(2, &mut show);
    let after = stage.widget("Tools");
    assert_eq!([after[0] - before[0], after[1] - before[1]], [50.0, 30.0]);
    stage.click_on("close window", &mut show);
    assert!(!open.get());
}

fn menu() -> Tree {
    let mut tree = Tree::default();
    let panel = tree.add(tree.root(), Node::panel("menu", Place::Middle, 500.0));
    tree.add(panel, Node::title("title", "Pause"));
    tree.add(panel, Node::toggle("sound", "Sound", true).hint("All of it"));
    tree.add(panel, Node::slider("volume", "Volume", 0.5));
    let row = tree.add(panel, Node::new("row", Kind::Row));
    tree.add(row, Node::button("leave", "Leave").part(Part::Fixed(120.0)));
    tree.add(row, Node::button("play", "Play"));
    tree
}

#[test]
fn a_tree_is_shown_found_and_answers() {
    let (mut stage, tree) = (Stage::new(), RefCell::new(menu()));
    let mut show = |ui: &mut Ui<'_>| tree.borrow_mut().show(ui);
    stage.run(3, &mut show);
    let find = |path: &str| tree.borrow().find(path).expect("node");
    let (play, sound) = (find("menu/row/play"), find("menu/sound"));
    assert_eq!(tree.borrow().path(play), "menu/row/play");
    assert_eq!(stage.widget("Leave")[2], 120.0);
    stage.click_on("Play", &mut show);
    assert!(tree.borrow().pressed(play) && !tree.borrow().pressed(sound));
    stage.click_on("Sound", &mut show);
    assert!(tree.borrow().changed(sound) && !tree.borrow().pressed(play));
    assert_eq!(
        tree.borrow().get(sound).unwrap().kind,
        Kind::Toggle("Sound".into(), false)
    );
    if let Some(node) = tree.borrow_mut().get_mut(play) {
        node.kind = Kind::Button("Weiter".into(), Tone::Accent);
        node.paint = Some(Paint::light());
    }
    stage.memory.focus_node(play);
    stage.run(1, &mut show);
    stage.accept(&mut show);
    assert!(tree.borrow().pressed(play));
    tree.borrow_mut().get_mut(sound).unwrap().shown = false;
    stage.run(2, &mut show);
    assert!(!stage.shows("Sound"));
}

#[test]
fn a_tree_is_changed_like_a_scene() {
    let mut tree = menu();
    let find = |tree: &Tree, path: &str| tree.find(path);
    let (panel, row) = (find(&tree, "menu").unwrap(), find(&tree, "menu/row").unwrap());
    let play = find(&tree, "menu/row/play").unwrap();
    assert!(!tree.move_to(panel, row, 0) && !tree.move_to(panel, panel, 0));
    assert!(tree.move_to(play, panel, 0));
    assert_eq!(
        (tree.path(play).as_str(), tree.children(panel)[0]),
        ("menu/play", play)
    );
    let count = tree.len();
    let copied = tree.copy(row, panel).unwrap();
    assert_eq!((tree.len(), tree.children(copied).len()), (count + 2, 1));
    let inner = tree.copy(panel, panel).unwrap();
    assert_eq!(tree.len(), (count + 2) * 2);
    assert!(tree.remove(inner) && !tree.remove(inner) && tree.len() == count + 2);
    assert!(tree.get(inner).is_none());
    let fresh = tree.add(panel, Node::button("new", "New"));
    assert!(fresh != inner && tree.get(fresh).is_some());
    assert!(!tree.remove(tree.root()));
}

#[test]
fn a_good_menu_is_clean_on_every_screen() {
    let mut volume = 0.5;
    let mut on = true;
    let faults = prove(SCREENS, |ui| {
        ui.panel("menu", Place::Middle, 640.0, |ui| {
            ui.title("Settings");
            ui.toggle("Sound", &mut on);
            ui.slider("Volume", &mut volume, &Slide::default());
            ui.text("Voices stay louder than music, so that nothing important is lost.");
            for index in 0..14 {
                ui.button(&format!("Row {index}"));
            }
        });
    });
    let faults: Vec<_> = faults.iter().map(ToString::to_string).collect();
    assert!(faults.is_empty(), "{}", faults.join("\n"));
    let mut tree = menu();
    assert_eq!(prove(SCREENS, |ui| tree.show(ui)), []);
}

#[test]
fn every_flaw_is_found() {
    let found = |show: &mut dyn FnMut(&mut Ui<'_>)| {
        let mut flaws: Vec<_> = prove(&SCREENS[..1], show)
            .iter()
            .map(|fault| fault.flaw)
            .collect();
        flaws.dedup();
        flaws
    };
    let button = |ui: &mut Ui<'_>, text: &str| {
        ui.button(text);
    };
    assert_eq!(
        found(&mut |ui| ui.panel("p", Place::Middle, 200.0, |ui| button(ui, &"long ".repeat(9)))),
        [Flaw::Cut]
    );
    assert_eq!(
        found(&mut |ui| {
            let id = ui.id("free");
            ui.touch(id, [0.0; 4]);
            ui.gap(2000.0);
            button(ui, "Lost");
        }),
        [Flaw::Outside]
    );
    assert_eq!(
        found(&mut |ui| {
            ui.panel("a", Place::Middle, 300.0, |ui| button(ui, "A"));
            ui.panel("b", Place::Middle, 300.0, |ui| button(ui, "B"));
        }),
        [Flaw::Overlaps]
    );
    assert_eq!(
        found(&mut |ui| ui.styled(
            |look| look.row = 20.0,
            |ui| ui.panel("p", Place::Middle, 300.0, |ui| button(ui, ""))
        )),
        [Flaw::Small]
    );
    assert_eq!(
        found(&mut |ui| ui.styled(
            |look| look.letters = 8.0,
            |ui| ui.panel("p", Place::Middle, 300.0, |ui| ui.label("tiny"))
        )),
        [Flaw::Unreadable]
    );
}
