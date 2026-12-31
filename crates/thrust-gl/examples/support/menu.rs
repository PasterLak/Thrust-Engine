use thrust_ui::{
    Align, Ask, Column, Curve, Dot, Kind, Look, Memory, Menu as Orders, Node, NodeId, Number, Paint, Part,
    Pen, PictureId, Place, Rows, Sign, Slide, Slot, Tone, Tree, Ui, UiInput,
};

pub const ICON: u32 = 64;
const LANGUAGES: [&str; 4] = ["English", "Deutsch", "Русский", "Español"];
const QUALITIES: [&str; 4] = ["Low", "Middle", "High", "Highest"];
const LOOKS: [&str; 3] = ["Dark", "Light", "High contrast"];
const PAGES: [&str; 7] = ["Game", "Sound", "Saves", "Bag", "Tools", "Keys", "Data"];
const FILES: [[&str; 3]; 6] = [
    ["harbour.scene", "Scene", "412 KB"],
    ["lamp.mesh", "Mesh", "88 KB"],
    ["rope.png", "Picture", "1.2 MB"],
    ["tide.wav", "Sound", "3.4 MB"],
    ["boat.mesh", "Mesh", "640 KB"],
    ["night.scene", "Scene", "207 KB"],
];
const SPEEDS: [f32; 12] = [
    58.0, 60.0, 59.0, 44.0, 52.0, 60.0, 60.0, 57.0, 38.0, 55.0, 60.0, 59.0,
];
const BLUE: [u8; 4] = [90, 160, 240, 255];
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
    rows: Rows,
    pub windows: bool,
    pub wheel: bool,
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
            rows: Rows {
                count: FILES.len(),
                chosen: Some(2),
                ..Rows::default()
            },
            windows: false,
            wheel: false,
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
            if self.windows {
                self.apart(ui);
            } else if self.wheel {
                ui.wheel(&["Rope", "Lamp", "Map", "Knife", "Bread"], 230.0, [0.6, -0.5]);
                ui.marker("Harbour", [2000.0, 300.0], true, BLUE);
            } else {
                self.main(ui);
            }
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
                4 => self.workshop(ui),
                5 => self.keys(ui),
                _ => self.data(ui),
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

    fn keys(&mut self, ui: &mut Ui<'_>) {
        ui.binding(
            "Jump",
            &[Sign::Key("Space"), Sign::Round("A", [96, 178, 80, 255])],
            None,
        );
        ui.binding("Light", &[Sign::Key("L")], None);
        ui.rich("Hold [key:Left Shift] to [accent]run[/]. Running is [danger]loud[/], and wolves hear well.");
        ui.hints(&[(Sign::Key("Enter"), "Choose"), (Sign::Key("Esc"), "Back")]);
    }

    fn data(&mut self, ui: &mut Ui<'_>) {
        ui.menu_bar(&[
            Orders {
                name: "File",
                items: &["Open\tCtrl+O", "Save\tCtrl+S"],
            },
            Orders {
                name: "Edit",
                items: &["Undo\tCtrl+Z", "Redo\tCtrl+Y"],
            },
        ]);
        let columns = [("Name", 2.0), ("Kind", 1.0), ("Size", 1.0)].map(|(name, share)| Column {
            name,
            part: Part::Share(share),
        });
        ui.table("files", 190.0, &columns, &mut self.rows, |ui, row, column| {
            ui.cell(FILES[row][column]);
        });
        let curve = Curve {
            name: "Frames a second",
            values: &SPEEDS,
            color: BLUE,
        };
        ui.graph(130.0, 0.0..=80.0, &[curve]);
    }

    fn apart(&mut self, ui: &mut Ui<'_>) {
        ui.window("Bag", [180.0, 160.0], 460.0, |ui| self.things(ui));
        ui.window("Map", [560.0, 330.0], 360.0, |ui| {
            let dots = [([0.3, 0.4], BLUE), ([0.7, 0.6], [232, 158, 62, 255])];
            let dots = dots.map(|(at, color)| Dot {
                at,
                size: 12.0,
                color,
            });
            ui.map(300.0, None, [0.0, 0.0, 1.0, 1.0], &dots);
            let mut boat = |ui: &mut Ui<'_>| {
                ui.branch("Boat", false, None);
            };
            ui.branch("Harbour", true, Some(&mut boat));
        });
    }

    fn question(&mut self, ui: &mut Ui<'_>) {
        let ask = Ask {
            title: "Leave the game?",
            text: "What happened since the last save will be lost.",
            yes: "Leave",
            no: "Stay",
            danger: true,
        };
        if let Some(leaves) = ui.ask(&ask) {
            (self.leaves, self.asks) = (leaves, false);
        }
    }
}
