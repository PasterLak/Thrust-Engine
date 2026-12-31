use crate::memory::mark;
use crate::{Color, Memory, Paint, Panel, Part, PictureId, Place, Tone};
use thrust_text::Align;

mod read;
mod show;
mod write;

const WIDGET: &str = "node";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NodeId {
    index: u32,
    turn: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Pressed,
    Changed,
    Accepted,
    Dropped(u64),
    Closed,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Kind {
    #[default]
    Column,
    Row,
    Rows(f32),
    Grid(usize),
    Tiles(f32),
    Aligned(f32, Align),
    Panel(Panel),
    Window([f32; 2], f32),
    Sideways(f32, f32),
    Shade,
    Scroll(f32),
    Rest,
    Fold(String),
    Pages(usize),
    Title(String),
    Label(String),
    Text(String, Align, Option<Color>),
    Rich(String),
    Line,
    Gap(f32),
    Button(String, Tone),
    Entry(String, String),
    Toggle(String, bool),
    Slider {
        text: String,
        value: f32,
        range: [f32; 2],
        step: f32,
        shown: f32,
        unit: String,
    },
    Choice {
        text: String,
        value: usize,
        names: Vec<String>,
        list: bool,
    },
    Tabs(usize, Vec<String>),
    Field {
        text: String,
        value: String,
        most: usize,
    },
    Area {
        value: String,
        height: f32,
        most: usize,
    },
    Number {
        text: String,
        value: f64,
        range: [f64; 2],
        step: f64,
        decimals: usize,
        unit: String,
    },
    Progress(String, f32),
    Picture(PictureId, [f32; 2]),
    Slot {
        picture: Option<PictureId>,
        count: u32,
        chosen: bool,
        side: f32,
        payload: Option<u64>,
    },
    Own(f32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub name: String,
    pub kind: Kind,
    pub shown: bool,
    pub enabled: bool,
    pub part: Part,
    pub hint: String,
    pub paint: Option<Paint>,
}

struct Held {
    node: Node,
    parent: Option<NodeId>,
    children: Vec<NodeId>,
    turn: u32,
    used: bool,
}

pub struct Tree {
    held: Vec<Held>,
    free: Vec<u32>,
    events: Vec<(NodeId, Event)>,
}

impl Default for Node {
    fn default() -> Self {
        Self {
            name: String::new(),
            kind: Kind::Column,
            shown: true,
            enabled: true,
            part: Part::Share(1.0),
            hint: String::new(),
            paint: None,
        }
    }
}

impl Node {
    pub fn new(name: &str, kind: Kind) -> Self {
        Self {
            name: name.to_owned(),
            kind,
            ..Self::default()
        }
    }

    pub fn panel(name: &str, place: Place, width: f32) -> Self {
        let panel = Panel {
            place,
            width,
            ..Panel::default()
        };
        Self::new(name, Kind::Panel(panel))
    }

    pub fn button(name: &str, text: &str) -> Self {
        Self::new(name, Kind::Button(text.to_owned(), Tone::Plain))
    }

    pub fn title(name: &str, text: &str) -> Self {
        Self::new(name, Kind::Title(text.to_owned()))
    }

    pub fn text(name: &str, text: &str) -> Self {
        Self::new(name, Kind::Text(text.to_owned(), Align::Start, None))
    }

    pub fn toggle(name: &str, text: &str, on: bool) -> Self {
        Self::new(name, Kind::Toggle(text.to_owned(), on))
    }

    pub fn slider(name: &str, text: &str, value: f32) -> Self {
        let kind = Kind::Slider {
            text: text.to_owned(),
            value,
            range: [0.0, 1.0],
            step: 0.05,
            shown: 100.0,
            unit: " %".to_owned(),
        };
        Self::new(name, kind)
    }

    pub fn choice(name: &str, text: &str, value: usize, names: &[&str]) -> Self {
        let kind = Kind::Choice {
            text: text.to_owned(),
            value,
            names: names.iter().map(|name| (*name).to_owned()).collect(),
            list: true,
        };
        Self::new(name, kind)
    }

    pub fn field(name: &str, text: &str, value: &str, most: usize) -> Self {
        let kind = Kind::Field {
            text: text.to_owned(),
            value: value.to_owned(),
            most,
        };
        Self::new(name, kind)
    }

    pub fn hint(mut self, hint: &str) -> Self {
        hint.clone_into(&mut self.hint);
        self
    }

    pub fn part(mut self, part: Part) -> Self {
        self.part = part;
        self
    }
}

impl NodeId {
    fn mark(self) -> u64 {
        mark(0, (self.index, self.turn, "tree"))
    }
}

impl Memory {
    pub fn focus_node(&mut self, id: NodeId) {
        self.wanted = Some(mark(id.mark(), (WIDGET, "key")));
        self.by_keys = true;
    }
}

impl Default for Tree {
    fn default() -> Self {
        let root = Held {
            node: Node::default(),
            parent: None,
            children: Vec::new(),
            turn: 0,
            used: true,
        };
        Self {
            held: vec![root],
            free: Vec::new(),
            events: Vec::new(),
        }
    }
}

impl Tree {
    pub fn root(&self) -> NodeId {
        NodeId { index: 0, turn: 0 }
    }

    pub fn len(&self) -> usize {
        self.held.len() - self.free.len() - 1
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn held(&self, id: NodeId) -> Option<&Held> {
        let held = self.held.get(id.index as usize)?;
        (held.used && held.turn == id.turn).then_some(held)
    }

    fn held_mut(&mut self, id: NodeId) -> Option<&mut Held> {
        let held = self.held.get_mut(id.index as usize)?;
        (held.used && held.turn == id.turn).then_some(held)
    }

    pub fn add(&mut self, parent: NodeId, node: Node) -> NodeId {
        let parent = if self.held(parent).is_some() {
            parent
        } else {
            self.root()
        };
        let id = if let Some(index) = self.free.pop() {
            let held = &mut self.held[index as usize];
            (held.node, held.parent, held.used) = (node, Some(parent), true);
            NodeId {
                index,
                turn: held.turn,
            }
        } else {
            self.held.push(Held {
                node,
                parent: Some(parent),
                children: Vec::new(),
                turn: 0,
                used: true,
            });
            NodeId {
                index: self.held.len() as u32 - 1,
                turn: 0,
            }
        };
        self.held[parent.index as usize].children.push(id);
        id
    }

    pub fn get(&self, id: NodeId) -> Option<&Node> {
        self.held(id).map(|held| &held.node)
    }

    pub fn get_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        self.held_mut(id).map(|held| &mut held.node)
    }

    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.held(id)?.parent
    }

    pub fn children(&self, id: NodeId) -> &[NodeId] {
        self.held(id).map_or(&[], |held| &held.children)
    }

    pub fn find(&self, path: &str) -> Option<NodeId> {
        let mut now = self.root();
        for name in path.split('/') {
            let mut children = self.children(now).iter();
            now = *children.find(|id| self.get(**id).is_some_and(|node| node.name == name))?;
        }
        Some(now)
    }

    pub fn path(&self, id: NodeId) -> String {
        let mut names = Vec::new();
        let mut now = id;
        while let (Some(node), Some(parent)) = (self.get(now), self.parent(now)) {
            names.push(node.name.as_str());
            now = parent;
        }
        names.reverse();
        names.join("/")
    }

    fn leave(&mut self, id: NodeId) {
        if let Some(parent) = self.parent(id)
            && let Some(held) = self.held_mut(parent)
        {
            held.children.retain(|child| *child != id);
        }
    }

    pub fn remove(&mut self, id: NodeId) -> bool {
        if id == self.root() || self.held(id).is_none() {
            return false;
        }
        self.leave(id);
        let mut open = vec![id];
        while let Some(id) = open.pop() {
            let held = &mut self.held[id.index as usize];
            open.append(&mut held.children);
            held.node = Node::default();
            (held.parent, held.used, held.turn) = (None, false, held.turn.wrapping_add(1));
            self.free.push(id.index);
        }
        true
    }

    pub fn move_to(&mut self, id: NodeId, parent: NodeId, place: usize) -> bool {
        let mut above = Some(parent);
        while let Some(now) = above {
            if now == id {
                return false;
            }
            above = self.parent(now);
        }
        if id == self.root() || self.held(id).is_none() || self.held(parent).is_none() {
            return false;
        }
        self.leave(id);
        self.held[id.index as usize].parent = Some(parent);
        let children = &mut self.held[parent.index as usize].children;
        children.insert(place.min(children.len()), id);
        true
    }

    pub fn copy(&mut self, id: NodeId, parent: NodeId) -> Option<NodeId> {
        let node = self.get(id)?.clone();
        let children = self.children(id).to_vec();
        let copied = self.add(parent, node);
        for child in children {
            if child != copied {
                self.copy(child, copied);
            }
        }
        Some(copied)
    }

    pub fn events(&self) -> &[(NodeId, Event)] {
        &self.events
    }

    fn had(&self, id: NodeId, event: Event) -> bool {
        self.events.contains(&(id, event))
    }

    pub fn pressed(&self, id: NodeId) -> bool {
        self.had(id, Event::Pressed)
    }

    pub fn changed(&self, id: NodeId) -> bool {
        self.had(id, Event::Changed)
    }

    pub fn accepted(&self, id: NodeId) -> bool {
        self.had(id, Event::Accepted)
    }
}
