use thrust_ui::{
    Align, Kind, Look, Memory, Node, NodeId, Number, Paint, Part, Pen, PictureId, Place, Slide, Slot, Tone,
    Tree, Ui, UiInput,
};

pub const ICON: u32 = 64;
const LANGUAGES: [&str; 4] = ["English", "Deutsch", "Русский", "Español"];
const QUALITIES: [&str; 4] = ["Low", "Middle", "High", "Highest"];
const LOOKS: [&str; 3] = ["Dark", "Light", "High contrast"];
const PAGES: [&str; 5] = ["Game", "Sound", "Saves", "Bag", "Tools"];
const SLOTS: [&str; 12] = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l"];

pub struct Menu {
    pub memory: Memory,
    pub input: UiInput,
    pub icons: Vec<PictureId>,
    pub look: usize,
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
    bag: [Option<(usize, u32)>; 12],
    tree: Tree,
    erase: NodeId,
    notes: String,
    mass: f64,
    asks: bool,
    pub leaves: bool,
}

pub fn icon(kind: u32) -> Vec<u8> {
    let half = ICON as f32 * 0.5;
    let color = [[230, 90, 70], [90, 190, 110], [90, 140, 240], [240, 200, 80]][kind as usize % 4];
    let mut pixels = Vec::new();
    for index in 0..ICON * ICON {
        let x = ((index % ICON) as f32 + 0.5 - half) / half;
        let y = ((index / ICON) as f32 + 0.5 - half) / half;
        let edge = match kind % 4 {
            0 => 0.9 - x.hypot(y),
            1 => 0.9 - x.abs() - y.abs(),
            2 => 0.75 - x.abs().max(y.abs()),
            _ => (0.8 - y).min(y + 0.9 - x.abs() * 1.9),
        };
        let light = 1.0 - (y * 0.25 + 0.2);
        let part = (edge * half + 0.5).clamp(0.0, 1.0);
        pixels.extend(color.map(|channel| (channel as f32 * light) as u8));
        pixels.push((part * 255.0) as u8);
    }
    pixels
}

fn tools() -> (Tree, NodeId) {
    let mut tree = Tree::default();
    let row = tree.add(tree.root(), Node::new("row", Kind::Row));
    let erase = Node::new("erase", Kind::Button("Erase".into(), Tone::Danger));
    let erase = tree.add(row, erase.part(Part::Fixed(130.0)));
    tree.add(
        row,
        Node::button("copy", "Copy").hint("A node of a tree, with a hint"),
    );
    tree.add(row, Node::choice("kind", "Kind", 1, &["Stone", "Wood", "Glass"]));
    (tree, erase)
}

impl Default for Menu {
    fn default() -> Self {
        let (tree, erase) = tools();
        let mut bag = [None; 12];
        for (slot, thing) in [(0, (0, 1)), (1, (1, 24)), (3, (2, 7)), (6, (3, 2))] {
            bag[slot] = Some(thing);
        }
        Self {
            memory: Memory::default(),
            input: UiInput {
                delta: 1.0 / 60.0,
                ..UiInput::default()
            },
            icons: Vec::new(),
            look: 0,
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
            bag,
            tree,
            erase,
            notes: "Bring rope and two lamps.\nThe tide turns at nine.".into(),
            mass: 12.5,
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
        self.show_in(pen, &Look::for_size(size), size);
    }

    pub fn show_in(&mut self, pen: &mut dyn Pen, look: &Look, size: [f32; 2]) {
        let mut memory = std::mem::take(&mut self.memory);
        let input = std::mem::take(&mut self.input);
        let mut look = *look;
        look.paint = [Paint::default(), Paint::light(), Paint::contrast()][self.look];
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
            ui.tabs(&mut self.page, &PAGES);
            match self.page {
                0 => self.game(ui),
                1 => self.sounds(ui),
                2 => self.list(ui),
                3 => self.things(ui),
                _ => self.workshop(ui),
            }
            ui.line();
            ui.row(&[1.0, 1.0], |ui, column| {
                if column == 0 {
                    self.asks |= ui.button("Leave");
                } else if ui.button_in("Back to the game", Tone::Accent) {
                    self.page = 0;
                }
            });
        });
    }

    fn game(&mut self, ui: &mut Ui<'_>) {
        ui.field("Name", &mut self.name, 16);
        ui.pick("Language", &mut self.language, &LANGUAGES);
        ui.choice("Quality", &mut self.quality, &QUALITIES);
        ui.tip("Higher settings need a stronger graphics card");
        ui.pick("Colors", &mut self.look, &LOOKS);
        let angle = Slide {
            range: 50.0..=110.0,
            step: 1.0,
            shown: 1.0,
            unit: "°",
        };
        ui.slider("Field of view", &mut self.view, &angle);
        ui.toggle("Shake the camera", &mut self.shake);
    }

    fn sounds(&mut self, ui: &mut Ui<'_>) {
        ui.toggle("Sound", &mut self.sound);
        ui.enabled(self.sound, |ui| {
            ui.slider("Volume", &mut self.volume, &Slide::default());
        });
        ui.text("Voices and warnings stay louder than music, so that nothing important is lost.");
    }

    fn list(&mut self, ui: &mut Ui<'_>) {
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

    fn things(&mut self, ui: &mut Ui<'_>) {
        ui.label("Drag things from place to place");
        ui.grid(SLOTS.len(), 6, |ui, index| {
            let held = self.bag[index];
            let picture = held.and_then(|(kind, _)| self.icons.get(kind).copied());
            let slot = Slot {
                picture,
                count: held.map_or(0, |(_, count)| count),
                side: 84.0,
                ..Slot::default()
            };
            ui.slot(SLOTS[index], &slot);
            if let Some(from) = ui.dropped() {
                self.bag.swap(from as usize, index);
            }
            if held.is_some() {
                ui.drag(index as u64, picture);
            }
        });
        if let [first, second, ..] = self.icons[..] {
            ui.row(&[1.0, 1.0], |ui, column| {
                let (icon, name) = [(first, "Drink"), (second, "Give away")][column];
                ui.picture_button(name, icon, name);
            });
        }
    }

    fn workshop(&mut self, ui: &mut Ui<'_>) {
        self.tree.show(ui);
        if self.tree.pressed(self.erase) {
            self.notes.clear();
        }
        let number = Number {
            range: 0.0..=500.0,
            step: 0.5,
            decimals: 1,
            unit: " kg",
        };
        ui.number("Mass", &mut self.mass, &number);
        ui.area("Notes", &mut self.notes, 110.0, 400);
        ui.bars(&[3.0, 5.0, 4.0, 8.0, 6.0, 9.0, 7.0, 4.0, 6.0, 5.0], 10.0, 60.0);
        ui.paragraph("Ten days of catch", Align::Middle, ui.look().paint.faint);
    }

    fn question(&mut self, ui: &mut Ui<'_>) {
        ui.shade();
        ui.panel("question", Place::Middle, 420.0, |ui| {
            ui.text("Leave the game? What happened since the last save will be lost.");
            ui.row(&[1.0, 1.0], |ui, column| {
                if column == 0 && ui.button_in("Leave", Tone::Danger) {
                    self.leaves = true;
                }
                if column == 1 && ui.button("Stay") || ui.back() {
                    self.asks = false;
                }
            });
        });
    }
}
