use thrust_ui::{Color, Edit, Look, Memory, Pen, Place, Rect, Slide, Step, Tile, Ui, UiInput};

const SIZE: [f32; 2] = [1280.0, 1080.0];

#[derive(Default)]
struct Notes {
    texts: Vec<(String, [f32; 2])>,
    tiles: Vec<Tile>,
    clip: Option<Rect>,
    clips: usize,
}

impl Pen for Notes {
    fn width(&mut self, text: &str, size: f32) -> f32 {
        text.chars().count() as f32 * size * 0.5
    }

    fn tile(&mut self, tile: &Tile) {
        self.tiles.push(*tile);
    }

    fn text(&mut self, text: &str, start: [f32; 2], _size: f32, _color: Color) {
        self.texts.push((text.to_owned(), start));
    }

    fn clip(&mut self, area: Option<Rect>) {
        self.clip = area;
        self.clips += 1;
    }
}

#[derive(Default)]
struct Game {
    memory: Memory,
    notes: Notes,
    input: UiInput,
    sound: bool,
    volume: f32,
    quality: usize,
    name: String,
    played: u32,
    asks: bool,
    left: u32,
    picked: Option<usize>,
}

impl Game {
    fn new() -> Self {
        let mut game = Self {
            volume: 0.5,
            ..Self::default()
        };
        game.input.delta = 0.02;
        game.run(3);
        game
    }

    fn run(&mut self, frames: usize) {
        for _ in 0..frames {
            self.notes = Notes::default();
            let Self {
                memory,
                notes,
                input,
                sound,
                volume,
                quality,
                name,
                played,
                asks,
                left,
                picked,
            } = self;
            memory.frame(notes, &Look::default(), input, SIZE, |ui: &mut Ui<'_>| {
                ui.panel("menu", Place::Middle, 500.0, |ui| {
                    ui.title("Pause");
                    *played += u32::from(ui.button("Play"));
                    ui.toggle("Sound", sound);
                    ui.slider("Volume", volume, &Slide::default());
                    ui.choice("Quality", quality, &["Low", "Middle", "High"]);
                    ui.field("Name", name, 8);
                    ui.scroll("list", 120.0, |ui| {
                        for index in 0..20 {
                            if ui.button(&format!("Entry {index}")) {
                                *picked = Some(index);
                            }
                        }
                    });
                    ui.enabled(false, |ui| *played += 100 * u32::from(ui.button("Locked")));
                    *asks |= ui.button("Leave");
                    ui.tip("Back to the start");
                });
                if *asks {
                    ui.shade();
                    ui.panel("sure", Place::Middle, 300.0, |ui| {
                        ui.text("Do you really want to leave the game and lose what was not saved?");
                        ui.row(&[1.0, 1.0], |ui, column| {
                            if column == 0 && ui.button("Yes") {
                                *left += 1;
                            }
                            if column == 1 && ui.button("No") || ui.back() {
                                *asks = false;
                            }
                        });
                    });
                }
            });
            self.input.step = [0; 2];
            (self.input.accept, self.input.back) = (false, false);
            self.input.edits.clear();
            self.input.pasted.clear();
        }
    }

    fn place(&self, text: &str) -> [f32; 2] {
        let found = self.notes.texts.iter().rev().find(|(shown, _)| shown == text);
        let Some((_, [x, y])) = found else {
            panic!("{text} is not shown in {:?}", self.notes.texts);
        };
        [x + 4.0, y - 4.0]
    }

    fn press(&mut self, at: [f32; 2]) {
        self.input.pointer = Some(at);
        self.run(1);
        self.input.down = true;
        self.run(1);
    }

    fn click(&mut self, text: &str) {
        self.press(self.place(text));
        self.input.down = false;
        self.run(1);
    }

    fn step(&mut self, step: [i32; 2]) {
        self.input.step = step;
        self.run(1);
    }

    fn accept(&mut self) {
        self.input.accept = true;
        self.run(1);
    }
}

#[test]
fn a_pointer_uses_every_widget() {
    let mut game = Game::new();
    game.click("Play");
    game.click("Sound");
    game.click(">");
    assert!(game.played == 1 && game.sound && game.quality == 1);
    let [x, y] = game.place("Volume");
    game.press([x + 260.0, y]);
    let half = game.volume;
    game.input.pointer = Some([x + 2000.0, y + 300.0]);
    game.run(1);
    assert!(half > 0.2 && half < 0.9 && game.volume == 1.0);
    assert!((half / 0.05 - (half / 0.05).round()).abs() < 1e-4);
    game.input.down = false;
    game.run(1);
    game.click("Locked");
    assert_eq!(game.played, 1);
}

#[test]
fn a_button_waits_for_the_release_over_it() {
    let mut game = Game::new();
    game.press(game.place("Play"));
    assert_eq!(game.played, 0);
    game.input.pointer = Some([5.0, 5.0]);
    game.run(1);
    game.input.down = false;
    game.run(1);
    assert_eq!(game.played, 0);
    game.input.down = true;
    game.run(1);
    game.input.pointer = Some(game.place("Play"));
    game.run(1);
    game.input.down = false;
    game.run(1);
    assert_eq!(game.played, 0);
}

#[test]
fn keys_and_gamepads_reach_everything() {
    let mut game = Game::new();
    game.accept();
    assert_eq!(game.played, 0);
    game.accept();
    assert_eq!(game.played, 1);
    game.step([0, 1]);
    game.accept();
    assert!(game.sound);
    game.step([0, 1]);
    game.step([1, 0]);
    game.step([1, 0]);
    assert!((game.volume - 0.6).abs() < 1e-5);
    game.step([0, 1]);
    game.step([-1, 0]);
    assert_eq!(game.quality, 2);
    game.step([0, 1]);
    for _ in 0..15 {
        game.step([0, 1]);
        game.run(2);
    }
    game.accept();
    assert_eq!(game.picked, Some(14));
    for _ in 0..6 {
        game.step([0, 1]);
        game.run(2);
    }
    game.accept();
    assert!(game.asks);
    game.run(2);
    game.step([0, -1]);
    game.step([1, 0]);
    game.accept();
    assert!(!game.asks && game.left == 0);
}

#[test]
fn what_lies_under_a_question_rests() {
    let mut game = Game::new();
    let play = game.place("Play");
    game.click("Leave");
    game.run(3);
    game.press(play);
    game.input.down = false;
    game.run(1);
    assert_eq!(game.played, 0);
    let lines = game
        .notes
        .texts
        .iter()
        .filter(|(text, _)| text.contains("really") || text.contains("saved"));
    assert_eq!(lines.count(), 2);
    game.click("Yes");
    assert_eq!(game.left, 1);
    game.input.back = true;
    game.run(3);
    assert!(!game.asks);
    game.click("Play");
    assert_eq!(game.played, 1);
}

#[test]
fn text_is_written_and_mended() {
    let mut game = Game::new();
    game.click("Name");
    assert!(game.memory.takes_text());
    for letter in "Füñf99999".chars() {
        game.input.edits.push(Edit::Write(letter));
    }
    game.run(1);
    assert_eq!(game.name, "Füñf9999");
    for edit in [
        Edit::Move(Step::Home),
        Edit::Move(Step::Right),
        Edit::Delete,
        Edit::Move(Step::End),
        Edit::Erase,
        Edit::Write('é'),
    ] {
        game.input.edits.push(edit);
    }
    game.run(1);
    assert_eq!(game.name, "Fñf999é");
    game.accept();
    assert!(!game.memory.takes_text());
}

#[test]
fn a_part_of_a_text_is_chosen_copied_and_replaced() {
    let mut game = Game::new();
    game.name = "ab été".into();
    game.click("Name");
    let mut run = |edits: &[Edit], pasted: &str| {
        game.input.edits.extend(edits);
        game.input.pasted.push_str(pasted);
        game.run(1);
        (game.name.clone(), game.memory.copied())
    };
    let end = Edit::Move(Step::End);
    let word = Edit::Select(Step::WordLeft);
    assert_eq!(
        run(&[end, word, Edit::Copy], ""),
        ("ab été".into(), Some("été".into()))
    );
    assert_eq!(run(&[Edit::Move(Step::Left), Edit::Write('_')], "").0, "ab _été");
    assert_eq!(
        run(&[end, word, Edit::Cut], ""),
        ("ab ".into(), Some("_été".into()))
    );
    assert_eq!(run(&[], " x\ty\u{7}z longer ").0, "ab x yz ");
    assert_eq!(run(&[Edit::All], "ü").0, "ü");
    assert_eq!(
        run(&[Edit::Copy, Edit::All, Edit::Erase, Edit::Delete], ""),
        (String::new(), None)
    );
}

#[test]
fn a_long_text_follows_the_caret_and_the_mouse_chooses() {
    let mut game = Game::new();
    game.name = "x".repeat(80);
    game.click("Name");
    game.input.edits.push(Edit::Move(Step::End));
    game.run(2);
    let find = |game: &Game| {
        let mut texts = game.notes.texts.iter();
        texts
            .find(|(text, _)| text.starts_with("xx"))
            .map_or([0.0; 2], |(_, place)| *place)
    };
    let after = find(&game);
    game.input.edits.push(Edit::Move(Step::Home));
    game.run(2);
    let start = find(&game);
    assert!(after[0] < start[0] - 100.0, "{after:?} {start:?}");
    game.input.pointer = Some([start[0] + 1.0, start[1] - 4.0]);
    game.run(1);
    game.input.down = true;
    game.run(1);
    game.input.pointer = Some([start[0] + 60.0, start[1] - 4.0]);
    game.run(1);
    game.input.down = false;
    game.run(1);
    game.input.edits.push(Edit::Copy);
    game.run(1);
    let chosen = game.memory.copied().unwrap_or_default();
    assert!((3..12).contains(&chosen.len()), "{chosen}");
}

#[test]
fn a_list_scrolls_and_hides_the_rest() {
    let mut game = Game::new();
    let shown = |game: &Game| {
        let texts = game.notes.texts.iter().map(|(text, _)| text.clone());
        texts.filter(|text| text.starts_with("Entry")).collect::<Vec<_>>()
    };
    assert!(shown(&game).len() <= 4 && game.notes.clip.is_none() && game.notes.clips == 2);
    game.input.pointer = Some(game.place("Entry 1"));
    game.input.scroll = -100.0;
    game.run(1);
    game.input.scroll = 0.0;
    game.run(2);
    assert_eq!(shown(&game).last().map(String::as_str), Some("Entry 19"));
    game.click("Entry 19");
    assert_eq!(game.picked, Some(19));
}

#[test]
fn a_hint_comes_after_a_while_and_the_picture_settles() {
    let mut game = Game::new();
    game.input.pointer = Some(game.place("Leave"));
    game.run(5);
    let hint = |game: &Game| {
        game.notes
            .texts
            .iter()
            .any(|(text, _)| text == "Back to the start")
    };
    assert!(!hint(&game));
    game.run(40);
    assert!(hint(&game) && game.memory.is_settled() && game.memory.takes_pointer());
    game.input.pointer = Some([2.0, 2.0]);
    game.run(1);
    assert!(!hint(&game) && !game.memory.takes_pointer());
}

fn written(show: impl Fn(&mut Ui<'_>), input: &UiInput, frames: usize) -> Notes {
    let (mut memory, mut notes) = (Memory::default(), Notes::default());
    for _ in 0..frames {
        notes = Notes::default();
        memory.frame(&mut notes, &Look::for_size(SIZE), input, SIZE, |ui| {
            ui.panel("text", Place::Middle, 400.0, |ui| show(ui));
        });
    }
    notes
}

fn joined(notes: &Notes) -> String {
    notes.texts.iter().map(|(text, _)| text.as_str()).collect()
}

#[test]
fn a_text_without_spaces_breaks_and_loses_nothing() {
    let still = UiInput::default();
    for text in ["你好世界".repeat(20), "x".repeat(90)] {
        let notes = written(|ui| ui.text(&text), &still, 2);
        assert!(notes.texts.len() > 1);
        assert_eq!(joined(&notes), text);
    }
}

#[test]
fn arabic_starts_on_the_right_and_a_long_title_is_shortened() {
    let still = UiInput::default();
    let left = |text: &str| written(|ui| ui.text(text), &still, 2).texts[0].1[0];
    assert!(left("سلام") > left("abcd") + 200.0);
    let notes = written(|ui| ui.title(&"long ".repeat(40)), &still, 2);
    let shown = &notes.texts[0].0;
    assert!(shown.ends_with("long…") && shown.len() < 100, "{shown}");
}

#[test]
fn a_long_hint_stays_on_the_screen() {
    let show = |ui: &mut Ui<'_>| {
        ui.button("Go");
        ui.tip(&"a hint that goes on ".repeat(12));
    };
    let place = written(show, &UiInput::default(), 2).texts[0].1;
    let input = UiInput {
        pointer: Some(place),
        delta: 0.1,
        ..UiInput::default()
    };
    let notes = written(show, &input, 20);
    assert!(notes.texts.len() > 3, "{:?}", notes.texts);
    let tip = notes.tiles.last().expect("tip").place;
    assert!(tip[0] >= 0.0 && tip[0] + tip[2] <= SIZE[0]);
    assert!(tip[1] >= 0.0 && tip[1] + tip[3] <= SIZE[1]);
}
