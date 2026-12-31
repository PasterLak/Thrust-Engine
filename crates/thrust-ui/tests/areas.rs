mod support;

use support::{Notes, SIZE, Stage};
use thrust_ui::{Cursor, Memory, Number, Place, Ui};

#[test]
fn widgets_stand_in_a_place_given_by_the_program() {
    let mut stage = Stage::new();
    let mut clicks = 0;
    let mut show = |ui: &mut Ui<'_>| {
        ui.at("side", [600.0, 300.0, 200.0, 90.0], |ui| {
            clicks += usize::from(ui.button("in"));
            ui.button("half");
            ui.button("out");
        });
    };
    stage.run(2, &mut show);
    assert_eq!(stage.widget("in")[..3], [600.0, 300.0, 200.0]);
    assert!(stage.memory.find("out").is_none());
    stage.click_on("in", &mut show);
    assert_eq!(clicks, 1);
}

#[test]
fn a_program_with_places_of_its_own_shares_the_pointer_with_widgets() {
    let mut stage = Stage::new();
    let mut memory = Memory::default();
    let mut frame = |stage: &Stage| {
        let mut pressed = false;
        memory.open(&stage.look, &stage.input);
        let inside = stage.input.pointer.is_some_and(|[x, _]| x < 100.0);
        let own = memory.feel(7, inside, &stage.input);
        let mut notes = Notes::default();
        memory.part(&mut notes, &stage.look, &stage.input, SIZE).at(
            "rest",
            [100.0, 0.0, 300.0, 300.0],
            |ui| pressed = ui.button("b"),
        );
        memory.close(&mut notes, &stage.look, &stage.input, SIZE);
        (own, pressed, memory.is_held())
    };
    stage.input.pointer = Some([50.0, 20.0]);
    frame(&stage);
    stage.input.down = true;
    let (own, _, held) = frame(&stage);
    assert!(own.pressed && own.held && held);
    stage.input.pointer = Some([200.0, 20.0]);
    frame(&stage);
    stage.input.down = false;
    let (own, pressed, held) = frame(&stage);
    assert!(
        !own.clicked && !pressed && !held,
        "a drag from outside presses nothing"
    );
    stage.input.down = true;
    frame(&stage);
    stage.input.down = false;
    assert!(frame(&stage).1);
}

#[test]
fn a_window_is_stretched_by_its_corner_and_keeps_its_size() {
    let mut stage = Stage::new();
    let mut show = |ui: &mut Ui<'_>| {
        ui.stretched("Log", [100.0, 100.0], [300.0, 200.0], [200.0, 150.0], |ui| {
            for line in 0..20 {
                ui.within(line, |ui| {
                    ui.button("line");
                });
            }
        });
    };
    stage.run(3, &mut show);
    assert_eq!(stage.widget("Log"), [100.0, 100.0, 300.0, 200.0]);
    let head = stage.widget("close window");
    stage.input.scroll = -20.0;
    stage.point([200.0, 250.0], &mut show);
    stage.run(2, &mut show);
    assert_eq!(
        stage.widget("close window"),
        head,
        "the head does not scroll away"
    );
    stage.press([395.0, 295.0], &mut show);
    stage.point([495.0, 395.0], &mut show);
    stage.run(1, &mut show);
    assert_eq!(stage.widget("Log"), [100.0, 100.0, 400.0, 300.0]);
    stage.point([0.0, 0.0], &mut show);
    stage.release(&mut show);
    stage.run(1, &mut show);
    assert_eq!(stage.widget("Log"), [100.0, 100.0, 200.0, 150.0]);
    let saved = stage.memory.save();
    let mut later = Stage::new();
    later.memory.load(&saved);
    later.run(2, &mut show);
    assert_eq!(later.widget("Log"), [100.0, 100.0, 200.0, 150.0]);
}

#[test]
fn numbers_calculate_and_widgets_choose_the_cursor() {
    let mut stage = Stage::new();
    let (mut value, mut name) = (1.0, String::new());
    let mut show = |ui: &mut Ui<'_>| {
        ui.panel("p", Place::Middle, 300.0, |ui| {
            ui.number("n", &mut value, &Number::default());
            ui.field("f", &mut name, 9);
        });
    };
    stage.run(2, &mut show);
    let middle = |[left, top, width, height]: [f32; 4]| [left + width * 0.7, top + height * 0.5];
    let (number, field) = (middle(stage.widget("n")), middle(stage.widget("f")));
    stage.point(field, &mut show);
    assert_eq!(stage.memory.cursor(), Cursor::Text);
    stage.point(number, &mut show);
    assert_eq!(stage.memory.cursor(), Cursor::Wide);
    stage.click(number, &mut show);
    stage.write("2+3*4", &mut show);
    stage.accept(&mut show);
    stage.run(1, &mut show);
    stage.point([1.0, 1.0], &mut show);
    assert_eq!(stage.memory.cursor(), Cursor::Arrow);
    assert_eq!(value, 14.0);
}
