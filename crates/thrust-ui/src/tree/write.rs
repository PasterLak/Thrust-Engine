use super::read::{ALIGNS, PLACES, STEP, TONES};
use super::{Kind, Node, NodeId, Tree};
use crate::{Color, Paint, Panel, Part, PictureId, Place};
use std::fmt::Write;

fn called<T: PartialEq + Copy>(list: &[(&'static str, T)], wanted: &T) -> Option<&'static str> {
    let mut list = list.iter();
    list.find(|(_, value)| value == wanted).map(|(name, _)| *name)
}

fn quoted(out: &mut String, key: &str, text: &str) {
    let _ = write!(out, " {key}={text:?}");
}

fn hex([red, green, blue, alpha]: Color) -> String {
    format!("#{red:02x}{green:02x}{blue:02x}{alpha:02x}")
}

fn items(out: &mut String, names: &[String]) {
    names.iter().for_each(|name| quoted(out, "item", name));
}

fn panel(out: &mut String, panel: &Panel) {
    match (panel.place, called(&PLACES, &panel.place)) {
        (_, Some(name)) => drop(write!(out, " place={name}")),
        (Place::At([x, y]) | Place::Near([x, y, ..]) | Place::Beside([x, y, ..]), None) => {
            let _ = write!(out, " at={x},{y}");
        }
        _ => {}
    }
    let _ = write!(out, " width={}", panel.width);
    for (key, value) in [("height", panel.height), ("most", panel.most)] {
        if let Some(value) = value {
            let _ = write!(out, " {key}={value}");
        }
    }
    for (key, on) in [("bare", panel.bare), ("passive", panel.passive)] {
        flag(out, key, on);
    }
}

fn flag(out: &mut String, key: &str, on: bool) {
    if on {
        let _ = write!(out, " {key}");
    }
}

fn kind_name(kind: &Kind) -> &'static str {
    match kind {
        Kind::Column => "column",
        Kind::Row => "row",
        Kind::Grid(_) => "grid",
        Kind::Tiles(_) => "tiles",
        Kind::Aligned(..) => "aligned",
        Kind::Panel(_) => "panel",
        Kind::Window(..) => "window",
        Kind::Sideways(..) => "sideways",
        Kind::Shade => "shade",
        Kind::Rows(_) => "rows",
        Kind::Scroll(_) => "scroll",
        Kind::Rest => "rest",
        Kind::Fold(_) => "fold",
        Kind::Pages(_) => "pages",
        Kind::Title(_) => "title",
        Kind::Label(_) => "label",
        Kind::Text(..) => "text",
        Kind::Rich(_) => "rich",
        Kind::Line => "line",
        Kind::Gap(_) => "gap",
        Kind::Button(..) => "button",
        Kind::Entry(..) => "entry",
        Kind::Toggle(..) => "toggle",
        Kind::Slider { .. } => "slider",
        Kind::Choice { .. } => "choice",
        Kind::Tabs(..) => "tabs",
        Kind::Field { .. } => "field",
        Kind::Area { .. } => "area",
        Kind::Number { .. } => "number",
        Kind::Progress(..) => "progress",
        Kind::Picture(..) => "picture",
        Kind::Slot { .. } => "slot",
        Kind::Own(_) => "own",
    }
}

fn kind(out: &mut String, kind: &Kind, picture: &dyn Fn(PictureId) -> String) {
    match kind {
        Kind::Column | Kind::Row | Kind::Shade | Kind::Rest | Kind::Line => {}
        Kind::Grid(columns) => drop(write!(out, " columns={columns}")),
        Kind::Tiles(width) => drop(write!(out, " width={width}")),
        Kind::Aligned(width, align) => {
            let _ = write!(out, " width={width}");
            let align = called(&ALIGNS, align).unwrap_or("middle");
            let _ = write!(out, " align={align}");
        }
        Kind::Panel(own) => panel(out, own),
        Kind::Window([x, y], width) => drop(write!(out, " at={x},{y} width={width}")),
        Kind::Sideways(height, width) => drop(write!(out, " height={height} width={width}")),
        Kind::Rows(height) | Kind::Scroll(height) | Kind::Gap(height) | Kind::Own(height) => {
            let _ = write!(out, " height={height}");
        }
        Kind::Pages(page) => drop(write!(out, " page={page}")),
        Kind::Fold(text) | Kind::Title(text) | Kind::Label(text) | Kind::Rich(text) => {
            quoted(out, "text", text);
        }
        Kind::Text(text, align, color) => {
            quoted(out, "text", text);
            let _ = write!(out, " align={}", called(&ALIGNS, align).unwrap_or("start"));
            if let Some(color) = color {
                let _ = write!(out, " color={}", hex(*color));
            }
        }
        Kind::Button(text, tone) => {
            quoted(out, "text", text);
            if let Some(tone) = called(&TONES, tone).filter(|tone| *tone != "plain") {
                let _ = write!(out, " tone={tone}");
            }
        }
        Kind::Entry(text, value) => {
            quoted(out, "text", text);
            quoted(out, "value", value);
        }
        Kind::Toggle(text, on) => {
            quoted(out, "text", text);
            flag(out, "on", *on);
        }
        Kind::Slider {
            text,
            value,
            range: [low, high],
            step,
            shown,
            unit,
        } => {
            quoted(out, "text", text);
            let _ = write!(out, " value={value} range={low},{high} step={step} shown={shown}");
            quoted(out, "unit", unit);
        }
        Kind::Choice {
            text,
            value,
            names,
            list,
        } => {
            quoted(out, "text", text);
            let _ = write!(out, " value={value}");
            flag(out, "list", *list);
            items(out, names);
        }
        Kind::Tabs(value, names) => {
            let _ = write!(out, " value={value}");
            items(out, names);
        }
        Kind::Field { text, value, most } => {
            quoted(out, "text", text);
            quoted(out, "value", value);
            let _ = write!(out, " most={most}");
        }
        Kind::Area { value, height, most } => {
            quoted(out, "value", value);
            let _ = write!(out, " height={height} most={most}");
        }
        Kind::Number {
            text,
            value,
            range: [low, high],
            step,
            decimals,
            unit,
        } => {
            quoted(out, "text", text);
            let _ = write!(out, " value={value}");
            if [*low, *high] != [f64::MIN, f64::MAX] {
                let _ = write!(out, " range={low},{high}");
            }
            let _ = write!(out, " step={step} decimals={decimals}");
            quoted(out, "unit", unit);
        }
        Kind::Progress(text, part) => {
            quoted(out, "text", text);
            let _ = write!(out, " part={part}");
        }
        Kind::Picture(id, [width, height]) => {
            quoted(out, "picture", &picture(*id));
            let _ = write!(out, " size={width},{height}");
        }
        Kind::Slot {
            picture: own,
            count,
            chosen,
            side,
            payload,
        } => {
            if let Some(id) = own {
                quoted(out, "picture", &picture(*id));
            }
            let _ = write!(out, " count={count} side={side}");
            if let Some(payload) = payload {
                let _ = write!(out, " payload={payload}");
            }
            flag(out, "chosen", *chosen);
        }
    }
}

fn node(out: &mut String, node: &Node, picture: &dyn Fn(PictureId) -> String) {
    let _ = write!(out, "{} {:?}", kind_name(&node.kind), node.name);
    kind(out, &node.kind, picture);
    match node.part {
        Part::Share(1.0) => {}
        Part::Share(share) => drop(write!(out, " share={share}")),
        Part::Fixed(width) => drop(write!(out, " fixed={width}")),
    }
    flag(out, "hidden", !node.shown);
    flag(out, "disabled", !node.enabled);
    if !node.hint.is_empty() {
        quoted(out, "hint", &node.hint);
    }
    if let Some(paint) = node.paint {
        let Paint {
            panel,
            edge,
            widget,
            lit,
            accent,
            danger,
            text,
            faint,
            shade,
        } = paint;
        let colors = [panel, edge, widget, lit, accent, danger, text, faint, shade];
        let _ = write!(out, " paint={}", colors.map(hex).join(","));
    }
    out.push('\n');
}

impl Tree {
    pub fn save(&self) -> String {
        self.save_with(|id| id.0.to_string())
    }

    pub fn save_with(&self, picture: impl Fn(PictureId) -> String) -> String {
        let mut out = String::new();
        self.save_under(&mut out, self.root(), 0, &picture);
        out
    }

    fn save_under(&self, out: &mut String, id: NodeId, deep: usize, picture: &dyn Fn(PictureId) -> String) {
        for child in self.children(id) {
            if let Some(own) = self.get(*child) {
                out.extend(std::iter::repeat_n(' ', deep * STEP));
                node(out, own, picture);
                self.save_under(out, *child, deep + 1, picture);
            }
        }
    }
}
