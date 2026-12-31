use crate::raw::{Gpu, Group, RawBuffer, list, object, put};
use js_sys::Object;
use std::cell::RefCell;
use std::rc::Rc;
use thrust_core::QuickMap;
use wasm_bindgen::JsValue;

const VERTEX: u32 = 1;
const FRAGMENT: u32 = 2;
const BOTH: u32 = VERTEX | FRAGMENT;
const MOST_PARTS: usize = 16;
const MOST_GROUPS: usize = 2048;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[repr(usize)]
pub(crate) enum Kind {
    Frame,
    Material,
    Source,
    Cloud,
    Swarm,
    Things,
    Call,
    Paint,
    Deep,
}

#[derive(Clone, Copy)]
pub(crate) enum Part<'a> {
    Bytes(u32, &'a RawBuffer, usize),
    View(u32, &'a JsValue),
    Sampler(&'a JsValue),
}

#[derive(Clone, Copy)]
enum Slot {
    Uniform,
    Moving,
    Smooth,
    Compared,
    Flat(&'static str, &'static str),
    Many,
}

type Key = (Kind, [u32; MOST_PARTS]);

pub(crate) struct Groups {
    gpu: Gpu,
    layouts: Vec<JsValue>,
    known: RefCell<QuickMap<Key, Rc<Group>>>,
}

const FLOAT: Slot = Slot::Flat("float", "2d");
const SHADOW: Slot = Slot::Flat("depth", "2d-array");
const EXACT: Slot = Slot::Flat("unfilterable-float", "2d");
const NUMBERS: Slot = Slot::Flat("uint", "2d");

const LAYOUTS: [&[(u32, u32, Slot)]; 9] = [
    &[
        (0, BOTH, Slot::Uniform),
        (1, FRAGMENT, Slot::Uniform),
        (2, FRAGMENT, Slot::Smooth),
        (4, FRAGMENT, Slot::Compared),
        (5, FRAGMENT, FLOAT),
        (6, FRAGMENT, SHADOW),
        (7, FRAGMENT, NUMBERS),
        (8, FRAGMENT, FLOAT),
        (9, FRAGMENT, Slot::Flat("float", "cube")),
        (10, FRAGMENT, FLOAT),
        (11, FRAGMENT, SHADOW),
        (13, FRAGMENT, FLOAT),
        (14, FRAGMENT, Slot::Uniform),
    ],
    &[
        (0, FRAGMENT, Slot::Moving),
        (1, FRAGMENT, Slot::Smooth),
        (2, FRAGMENT, FLOAT),
        (3, FRAGMENT, FLOAT),
        (4, FRAGMENT, FLOAT),
    ],
    &[
        (0, FRAGMENT, Slot::Smooth),
        (1, FRAGMENT, FLOAT),
        (2, FRAGMENT, Slot::Flat("depth", "2d")),
        (3, FRAGMENT, FLOAT),
    ],
    &[(0, VERTEX, NUMBERS)],
    &[(0, VERTEX, Slot::Uniform)],
    &[(0, VERTEX, EXACT), (1, VERTEX, EXACT), (2, VERTEX, EXACT)],
    &[(0, BOTH, Slot::Moving)],
    &[
        (0, VERTEX, Slot::Uniform),
        (1, FRAGMENT, FLOAT),
        (2, FRAGMENT, FLOAT),
        (3, FRAGMENT, Slot::Smooth),
    ],
    &[(0, FRAGMENT, Slot::Many)],
];

fn described(&(binding, stages, slot): &(u32, u32, Slot)) -> Object {
    let made = object([("binding", binding.into()), ("visibility", stages.into())]);
    let (name, value) = match slot {
        Slot::Uniform => ("buffer", object([])),
        Slot::Moving => ("buffer", object([("hasDynamicOffset", true.into())])),
        Slot::Smooth => ("sampler", object([])),
        Slot::Compared => ("sampler", object([("type", "comparison".into())])),
        Slot::Many => (
            "texture",
            object([("sampleType", "depth".into()), ("multisampled", true.into())]),
        ),
        Slot::Flat(sample, dimension) => (
            "texture",
            object([("sampleType", sample.into()), ("viewDimension", dimension.into())]),
        ),
    };
    put(&made, name, &value);
    made
}

impl Part<'_> {
    fn number(&self) -> u32 {
        match self {
            Self::Bytes(number, ..) | Self::View(number, _) => *number,
            Self::Sampler(_) => 0,
        }
    }

    fn resource(&self) -> JsValue {
        match self {
            Self::Bytes(_, buffer, size) => object([
                ("buffer", JsValue::from((*buffer).clone())),
                ("size", (*size as f64).into()),
            ])
            .into(),
            Self::View(_, value) | Self::Sampler(value) => (*value).clone(),
        }
    }
}

impl Groups {
    pub fn new(gpu: &Gpu) -> Self {
        let layout = |slots: &&[(u32, u32, Slot)]| {
            gpu.create_bind_group_layout(&object([("entries", list(slots.iter().map(described)).into())]))
        };
        Self {
            gpu: gpu.clone(),
            layouts: LAYOUTS.iter().map(layout).collect(),
            known: RefCell::default(),
        }
    }

    pub fn layout(&self, kind: Kind) -> &JsValue {
        &self.layouts[kind as usize]
    }

    pub fn make(&self, kind: Kind, parts: &[(u32, Part)]) -> Group {
        let entries = parts
            .iter()
            .map(|(slot, part)| object([("binding", (*slot).into()), ("resource", part.resource())]));
        self.gpu.create_bind_group(&object([
            ("layout", self.layout(kind).clone()),
            ("entries", list(entries).into()),
        ]))
    }

    pub fn find(&self, kind: Kind, parts: &[(u32, Part)]) -> Rc<Group> {
        let mut key = [0; MOST_PARTS];
        for (place, (_, part)) in key.iter_mut().zip(parts) {
            *place = part.number();
        }
        let mut known = self.known.borrow_mut();
        if known.len() >= MOST_GROUPS {
            known.clear();
        }
        let made = || Rc::new(self.make(kind, parts));
        known.entry((kind, key)).or_insert_with(made).clone()
    }

    pub fn forget(&self) {
        self.known.borrow_mut().clear();
    }
}
