use thrust_ui::{Look, Memory, Pen, Place, Slide, Ui, UiInput};

const LANGUAGES: [&str; 4] = ["English", "Deutsch", "Русский", "Español"];
const QUALITIES: [&str; 4] = ["Low", "Middle", "High", "Highest"];

pub struct Menu {
    pub memory: Memory,
    pub input: UiInput,
    page: usize,
    sound: bool,
    shake: bool,
    volume: f32,
    view: f32,
    quality: usize,
    language: usize,
    name: String,
    chosen: usize,
    saves: Vec<String>,
    asks: bool,
    pub leaves: bool,
}

impl Default for Menu {
    fn default() -> Self {
        Self {
            memory: Memory::default(),
            input: UiInput {
                delta: 1.0 / 60.0,
                ..UiInput::default()
            },
            page: 0,
            sound: true,
            shake: false,
            volume: 0.7,
            view: 75.0,
            quality: 2,
            language: 0,
            name: "Traveller".into(),
            chosen: 0,
            saves: (1..=24).map(|index| format!("Harbour, day {index}")).collect(),
            asks: false,
            leaves: false,
        }
    }
}

impl Menu {
    pub fn ask(&mut self) {
        self.asks = true;
    }

    pub fn turn(&mut self, page: usize) {
        self.page = page;
    }

    pub fn show(&mut self, pen: &mut dyn Pen, size: [f32; 2]) {
        let mut memory = std::mem::take(&mut self.memory);
        let input = std::mem::take(&mut self.input);
        let look = Look::for_size(size);
        memory.frame(pen, &look, &input, size, |ui| {
            self.main(ui);
            if self.asks {
                self.question(ui);
            }
        });
        (self.memory, self.input) = (memory, input);
    }

    fn main(&mut self, ui: &mut Ui<'_>) {
        ui.panel("settings", Place::Middle, 640.0, |ui| {
            ui.title("Settings");
            ui.tabs(&mut self.page, &["Game", "Sound", "Saves"]);
            match self.page {
                0 => {
                    ui.field("Name", &mut self.name, 16);
                    ui.choice("Language", &mut self.language, &LANGUAGES);
                    ui.choice("Quality", &mut self.quality, &QUALITIES);
                    ui.tip("Higher settings need a stronger graphics card");
                    let angle = Slide {
                        range: 50.0..=110.0,
                        step: 1.0,
                        shown: 1.0,
                        unit: "°",
                    };
                    ui.slider("Field of view", &mut self.view, &angle);
                    ui.toggle("Shake the camera", &mut self.shake);
                }
                1 => {
                    ui.toggle("Sound", &mut self.sound);
                    ui.enabled(self.sound, |ui| {
                        ui.slider("Volume", &mut self.volume, &Slide::default());
                    });
                    ui.text("Voices and warnings stay louder than music, so that nothing important is lost.");
                }
                _ => {
                    ui.scroll("saves", 330.0, |ui| {
                        for (index, save) in self.saves.iter().enumerate() {
                            let state = if index == self.chosen { "chosen" } else { "" };
                            if ui.entry(save, state) {
                                self.chosen = index;
                            }
                        }
                    });
                    ui.progress("Space used", self.saves.len() as f32 / 32.0);
                }
            }
            ui.line();
            ui.row(&[1.0, 1.0], |ui, column| {
                if column == 0 {
                    self.asks |= ui.button("Leave");
                } else if ui.button("Back to the game") {
                    self.page = 0;
                }
            });
        });
    }

    fn question(&mut self, ui: &mut Ui<'_>) {
        ui.shade();
        ui.panel("question", Place::Middle, 420.0, |ui| {
            ui.text("Leave the game? What happened since the last save will be lost.");
            ui.row(&[1.0, 1.0], |ui, column| {
                if column == 0 && ui.button("Leave") {
                    self.leaves = true;
                }
                if column == 1 && ui.button("Stay") || ui.back() {
                    self.asks = false;
                }
            });
        });
    }
}
