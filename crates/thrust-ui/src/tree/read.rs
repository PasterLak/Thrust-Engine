use super::{Kind, Node, Tree};
use crate::{Color, Paint, Panel, Part, PictureId, Place, Tone};
use std::str::FromStr;
use thrust_core::{Error, Result};
use thrust_text::Align;

pub(super) const STEP: usize = 2;
const DEEPEST: usize = 64;

type Names<'a> = &'a dyn Fn(&str) -> Option<PictureId>;

pub(super) const PLACES: [(&str, Place); 10] = [
    ("middle", Place::Middle),
    ("top-left", Place::TopLeft),
    ("top", Place::Top),
    ("top-right", Place::TopRight),
    ("left", Place::Left),
    ("right", Place::Right),
    ("bottom-left", Place::BottomLeft),
    ("bottom", Place::Bottom),
    ("bottom-right", Place::BottomRight),
    ("whole", Place::Whole),
];
pub(super) const TONES: [(&str, Tone); 4] = [
    ("plain", Tone::Plain),
    ("accent", Tone::Accent),
    ("danger", Tone::Danger),
    ("bare", Tone::Bare),
];
pub(super) const ALIGNS: [(&str, Align); 3] = [
    ("start", Align::Start),
    ("middle", Align::Middle),
    ("end", Align::End),
];

struct Line<'a> {
    words: Vec<(&'a str, String)>,
    pictures: Names<'a>,
}

fn color(text: &str) -> Option<Color> {
    let digits = text.strip_prefix('#')?;
    let value = u32::from_str_radix(digits, 16).ok()?;
    match digits.len() {
        6 => Some((value << 8 | 255).to_be_bytes()),
        8 => Some(value.to_be_bytes()),
        _ => None,
    }
}

fn read_string(text: &str) -> Option<(String, &str)> {
    let mut out = String::new();
    let mut letters = text.char_indices();
    while let Some((at, letter)) = letters.next() {
        match letter {
            '"' => return Some((out, &text[at + 1..])),
            '\\' => match letters.next()?.1 {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                '0' => out.push('\0'),
                'u' => {
                    let rest = letters.as_str().strip_prefix('{')?;
                    let (code, _) = rest.split_once('}')?;
                    out.push(char::from_u32(u32::from_str_radix(code, 16).ok()?)?);
                    letters.nth(code.len() + 1)?;
                }
                other => out.push(other),
            },
            letter => out.push(letter),
        }
    }
    None
}

fn read_words(line: &str) -> Option<Vec<(&str, String)>> {
    let mut words = Vec::new();
    let mut rest = line.trim();
    while !rest.is_empty() {
        let end = rest.find([' ', '=', '"']).unwrap_or(rest.len());
        let (key, after) = rest.split_at(end);
        let (key, value) = match after.strip_prefix('=') {
            Some(value) => (key, value),
            None if after.starts_with('"') && key.is_empty() => ("", after),
            None => {
                words.push((key, String::new()));
                rest = after.trim_start();
                continue;
            }
        };
        rest = if let Some(text) = value.strip_prefix('"') {
            let (text, after) = read_string(text)?;
            words.push((key, text));
            after.trim_start()
        } else {
            let end = value.find(' ').unwrap_or(value.len());
            words.push((key, value[..end].to_owned()));
            value[end..].trim_start()
        };
    }
    Some(words)
}

impl Line<'_> {
    fn text(&self, key: &str) -> String {
        self.find(key).unwrap_or_default().to_owned()
    }

    fn find(&self, key: &str) -> Option<&str> {
        let mut words = self.words.iter().skip(2);
        words
            .find(|(own, _)| *own == key)
            .map(|(_, value)| value.as_str())
    }

    fn list(&self, key: &str) -> Vec<String> {
        let words = self.words.iter().skip(2).filter(|(own, _)| *own == key);
        words.map(|(_, value)| value.clone()).collect()
    }

    fn get<T: FromStr>(&self, key: &str, usual: T) -> Option<T> {
        self.find(key).map_or(Some(usual), |value| value.parse().ok())
    }

    fn pair<T: FromStr + Copy>(&self, key: &str, usual: [T; 2]) -> Option<[T; 2]> {
        let Some(value) = self.find(key) else {
            return Some(usual);
        };
        let (a, b) = value.split_once(',')?;
        Some([a.parse().ok()?, b.parse().ok()?])
    }

    fn one<T: Copy>(&self, key: &str, list: &[(&str, T)], usual: T) -> Option<T> {
        let Some(wanted) = self.find(key) else {
            return Some(usual);
        };
        list.iter()
            .find(|(name, _)| *name == wanted)
            .map(|(_, value)| *value)
    }

    fn color(&self, key: &str) -> Option<Option<Color>> {
        self.find(key).map_or(Some(None), |value| color(value).map(Some))
    }

    fn picture(&self) -> Option<Option<PictureId>> {
        let Some(name) = self.find("picture") else {
            return Some(None);
        };
        (self.pictures)(name).map(Some)
    }

    fn panel(&self) -> Option<Panel> {
        let usual = Panel::default();
        let optional = |key| {
            self.find(key)
                .map_or(Some(None), |value| value.parse().ok().map(Some))
        };
        let place = match self.find("at") {
            Some(_) => Place::At(self.pair("at", [0.0; 2])?),
            None => self.one("place", &PLACES, usual.place)?,
        };
        Some(Panel {
            place,
            width: self.get("width", usual.width)?,
            height: optional("height")?,
            most: optional("most")?,
            bare: self.find("bare").is_some(),
            passive: self.find("passive").is_some(),
        })
    }

    fn kind(&self) -> Option<Kind> {
        let text = || self.text("text");
        Some(match self.words.first()?.0 {
            "column" => Kind::Column,
            "row" => Kind::Row,
            "grid" => Kind::Grid(self.get("columns", 1)?),
            "tiles" => Kind::Tiles(self.get("width", 100.0)?),
            "aligned" => Kind::Aligned(
                self.get("width", 100.0)?,
                self.one("align", &ALIGNS, Align::Middle)?,
            ),
            "panel" => Kind::Panel(self.panel()?),
            "window" => Kind::Window(self.pair("at", [100.0; 2])?, self.get("width", 400.0)?),
            "sideways" => Kind::Sideways(self.get("height", 200.0)?, self.get("width", 1000.0)?),
            "shade" => Kind::Shade,
            "rows" => Kind::Rows(self.get("height", 0.0)?),
            "scroll" => Kind::Scroll(self.get("height", 200.0)?),
            "rest" => Kind::Rest,
            "fold" => Kind::Fold(text()),
            "pages" => Kind::Pages(self.get("page", 0)?),
            "title" => Kind::Title(text()),
            "label" => Kind::Label(text()),
            "text" => Kind::Text(
                text(),
                self.one("align", &ALIGNS, Align::Start)?,
                self.color("color")?,
            ),
            "rich" => Kind::Rich(text()),
            "line" => Kind::Line,
            "gap" => Kind::Gap(self.get("height", 8.0)?),
            "button" => Kind::Button(text(), self.one("tone", &TONES, Tone::Plain)?),
            "entry" => Kind::Entry(text(), self.text("value")),
            "toggle" => Kind::Toggle(text(), self.find("on").is_some()),
            "slider" => Kind::Slider {
                text: text(),
                value: self.get("value", 0.0)?,
                range: self.pair("range", [0.0, 1.0])?,
                step: self.get("step", 0.05)?,
                shown: self.get("shown", 100.0)?,
                unit: self.find("unit").unwrap_or(" %").to_owned(),
            },
            "choice" => Kind::Choice {
                text: text(),
                value: self.get("value", 0)?,
                names: self.list("item"),
                list: self.find("list").is_some(),
            },
            "tabs" => Kind::Tabs(self.get("value", 0)?, self.list("item")),
            "field" => Kind::Field {
                text: text(),
                value: self.text("value"),
                most: self.get("most", 100)?,
            },
            "area" => Kind::Area {
                value: self.text("value"),
                height: self.get("height", 120.0)?,
                most: self.get("most", 1000)?,
            },
            "number" => Kind::Number {
                text: text(),
                value: self.get("value", 0.0)?,
                range: self.pair("range", [f64::MIN, f64::MAX])?,
                step: self.get("step", 1.0)?,
                decimals: self.get("decimals", 2)?,
                unit: self.text("unit"),
            },
            "progress" => Kind::Progress(text(), self.get("part", 0.0)?),
            "picture" => Kind::Picture(self.picture()??, self.pair("size", [64.0; 2])?),
            "slot" => Kind::Slot {
                picture: self.picture()?,
                count: self.get("count", 0)?,
                chosen: self.find("chosen").is_some(),
                side: self.get("side", 64.0)?,
                payload: match self.find("payload") {
                    Some(value) => Some(value.parse().ok()?),
                    None => None,
                },
            },
            "own" => Kind::Own(self.get("height", 0.0)?),
            _ => return None,
        })
    }

    fn paint(&self) -> Option<Option<Paint>> {
        let Some(paint) = self.find("paint") else {
            return Some(None);
        };
        Some(Some(match paint {
            "dark" => Paint::default(),
            "light" => Paint::light(),
            "contrast" => Paint::contrast(),
            colors => {
                let mut colors = colors.split(',').map(color);
                let mut next = || colors.next().flatten();
                Paint {
                    panel: next()?,
                    edge: next()?,
                    widget: next()?,
                    lit: next()?,
                    accent: next()?,
                    danger: next()?,
                    text: next()?,
                    faint: next()?,
                    shade: next()?,
                }
            }
        }))
    }

    fn node(&self) -> Option<Node> {
        let part = match self.find("fixed") {
            Some(width) => Part::Fixed(width.parse().ok()?),
            None => Part::Share(self.get("share", 1.0)?),
        };
        let (key, value) = self.words.get(1)?;
        Some(Node {
            name: if key.is_empty() { value } else { *key }.to_owned(),
            kind: self.kind()?,
            shown: self.find("hidden").is_none(),
            enabled: self.find("disabled").is_none(),
            part,
            hint: self.text("hint"),
            paint: self.paint()?,
        })
    }
}

impl Tree {
    pub fn load(text: &str) -> Result<Self> {
        Self::load_with(text, |name| name.parse().ok().map(PictureId))
    }

    pub fn load_with(text: &str, pictures: impl Fn(&str) -> Option<PictureId>) -> Result<Self> {
        let mut tree = Self::default();
        let mut parents = vec![tree.root()];
        for (index, line) in text.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let broken = |why: &str| Error::new("ui.tree", format!("line {}: {why}: {line}", index + 1));
            let spaces = line.len() - line.trim_start_matches(' ').len();
            let deep = spaces / STEP;
            if !spaces.is_multiple_of(STEP) || deep >= parents.len() || deep >= DEEPEST {
                return Err(broken("wrong indent"));
            }
            let words = read_words(line).ok_or_else(|| broken("a text without its end"))?;
            let line = Line {
                words,
                pictures: &pictures,
            };
            let node = line.node().ok_or_else(|| broken("not a node"))?;
            parents.truncate(deep + 1);
            let id = tree.add(parents[deep], node);
            parents.push(id);
        }
        Ok(tree)
    }
}
