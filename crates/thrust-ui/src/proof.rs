use crate::ui::{Role, Seen, common};
use crate::{Color, Look, Memory, Pen, Rect, Screen, Tile, Ui, UiInput};
use std::fmt;

const FRAMES: usize = 4;
const LETTER: f32 = 0.55;
const LEAST_TARGET: f32 = 20.0;
const LEAST_FINGER: f32 = 34.0;
const LEAST_LETTERS: f32 = 8.0;
const SLACK: f32 = 1.5;

#[derive(Default)]
pub struct Ruler;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flaw {
    Outside,
    Cut,
    Small,
    Overlaps,
    Unreadable,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Fault {
    pub screen: Screen,
    pub flaw: Flaw,
    pub role: Role,
    pub name: String,
    pub place: Rect,
}

const fn screen(width: f32, height: f32) -> Screen {
    Screen {
        size: [width, height],
        density: 1.0,
        finger: false,
        zoom: 1.0,
        inset: [0.0; 4],
        widest: 0.0,
    }
}

const fn zoomed(width: f32, height: f32, zoom: f32) -> Screen {
    Screen {
        zoom,
        ..screen(width, height)
    }
}

const fn phone(width: f32, height: f32, density: f32, inset: [f32; 4]) -> Screen {
    Screen {
        density,
        finger: true,
        inset,
        ..screen(width, height)
    }
}

pub const SCREENS: &[Screen] = &[
    screen(800.0, 600.0),
    screen(1024.0, 768.0),
    screen(1280.0, 720.0),
    screen(1280.0, 800.0),
    screen(1280.0, 1024.0),
    screen(1366.0, 768.0),
    screen(1600.0, 1200.0),
    screen(1920.0, 1080.0),
    screen(1920.0, 1200.0),
    screen(2560.0, 1080.0),
    screen(2560.0, 1440.0),
    screen(3440.0, 1440.0),
    screen(3840.0, 2160.0),
    screen(5120.0, 1440.0),
    screen(5120.0, 2880.0),
    screen(1080.0, 1920.0),
    zoomed(1280.0, 720.0, 1.25),
    zoomed(1920.0, 1080.0, 0.8),
    zoomed(1920.0, 1080.0, 1.5),
    zoomed(3840.0, 2160.0, 1.25),
    phone(1080.0, 2400.0, 2.625, [0.0, 90.0, 0.0, 60.0]),
    phone(2400.0, 1080.0, 2.625, [90.0, 0.0, 0.0, 40.0]),
    phone(720.0, 1600.0, 2.0, [0.0, 48.0, 0.0, 48.0]),
    phone(1600.0, 720.0, 2.0, [48.0, 0.0, 48.0, 0.0]),
    phone(1170.0, 2532.0, 3.0, [0.0, 141.0, 0.0, 102.0]),
    phone(2532.0, 1170.0, 3.0, [141.0, 0.0, 141.0, 63.0]),
    phone(1640.0, 2360.0, 2.0, [0.0; 4]),
    phone(2560.0, 1600.0, 2.0, [0.0; 4]),
];

impl Pen for Ruler {
    fn width(&mut self, text: &str, size: f32) -> f32 {
        text.chars().count() as f32 * size * LETTER
    }
    fn tile(&mut self, _: &Tile) {}
    fn text(&mut self, _: &str, _: [f32; 2], _: f32, _: Color) {}
    fn clip(&mut self, _: Option<Rect>) {}
}

impl fmt::Display for Fault {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [width, height] = self.screen.size;
        let finger = if self.screen.finger { " finger" } else { "" };
        write!(
            out,
            "{width}x{height} zoom {}{finger}: {:?} {:?} \"{}\" at {:?}",
            self.screen.zoom, self.role, self.flaw, self.name, self.place
        )
    }
}

fn flaw(seen: &Seen, screen: &Screen, safe: Rect) -> Option<Flaw> {
    let [_, _, width, height] = seen.shown;
    if !seen.scrolled {
        let inside = common(seen.place, safe);
        let lost = (seen.place[2] - inside[2]).max(seen.place[3] - inside[3]);
        if lost > SLACK && seen.role != Role::Text {
            return Some(Flaw::Outside);
        }
    }
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    if seen.role == Role::Text {
        let letters = seen.letters / screen.density.max(1.0);
        return match seen.cut {
            true => Some(Flaw::Cut),
            false => (letters < LEAST_LETTERS).then_some(Flaw::Unreadable),
        };
    }
    let least = if screen.finger {
        LEAST_FINGER * screen.density
    } else {
        LEAST_TARGET
    };
    let small = seen.place[2].min(seen.place[3]) < least - SLACK;
    (small && seen.role != Role::Panel && seen.enabled).then_some(Flaw::Small)
}

pub fn prove(screens: &[Screen], mut show: impl FnMut(&mut Ui<'_>)) -> Vec<Fault> {
    let mut faults = Vec::new();
    for screen in screens {
        let mut memory = Memory::default();
        memory.watch(true);
        let look = Look::for_screen(screen);
        for _ in 0..FRAMES {
            memory.frame(&mut Ruler, &look, &UiInput::default(), screen.size, &mut show);
        }
        let mut found = |flaw: Flaw, seen: &Seen| {
            faults.push(Fault {
                screen: *screen,
                flaw,
                role: seen.role,
                name: seen.name.clone(),
                place: seen.place,
            });
        };
        let safe = look.safe(screen.size);
        for seen in memory.seen() {
            if let Some(flaw) = flaw(seen, screen, safe) {
                found(flaw, seen);
            }
        }
        let solid = |seen: &&Seen| seen.role != Role::Text;
        for (index, seen) in memory.seen().iter().enumerate() {
            let before = memory.seen()[..index].iter().filter(solid);
            let alike = before.filter(|other| {
                other.level == seen.level && (other.role == Role::Panel) == (seen.role == Role::Panel)
            });
            for other in alike.filter(|_| seen.role != Role::Text) {
                let [_, _, width, height] = common(seen.shown, other.shown);
                if width > SLACK && height > SLACK {
                    found(Flaw::Overlaps, seen);
                    break;
                }
            }
        }
    }
    faults
}
