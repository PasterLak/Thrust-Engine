use crate::formats::{DEPTH, PICTURE, shadow_format};
use crate::groups::{Groups, Kind};
use crate::raw::{Gpu, Pipeline, list, object, put};
use js_sys::Object;
use thrust_core::QuickMap;
use thrust_raster::Quality;
use thrust_raster::backend::{INFLUENCE, Look, VERTEX};
use wasm_bindgen::JsValue;

const SHADOW_SLOPE: f32 = 1.6;
const SHADOW_UNITS: i32 = 2;

macro_rules! groups {
    ($($name:literal),*) => { [$(include_str!(concat!(env!("OUT_DIR"), "/", $name, ".wgsl")),)* include_str!("../shaders/deepen.wgsl")] };
}

const SOURCES: [&str; 18] = groups!(
    "mesh",
    "mesh_bones",
    "surface",
    "surface_rich",
    "glass",
    "glass_rich",
    "water",
    "water_rich",
    "veil",
    "sky",
    "sky_rich",
    "flock",
    "flock_rich",
    "screen",
    "contacts",
    "splat",
    "paint"
);

#[derive(Clone, Copy)]
#[repr(usize)]
enum Module {
    Mesh,
    Bones,
    Surface,
    RichSurface,
    Glass,
    RichGlass,
    Water,
    RichWater,
    Veil,
    Sky,
    RichSky,
    Flock,
    RichFlock,
    Screen,
    Contacts,
    Splat,
    Paint,
    Deepen,
}

impl Module {
    fn richly(self) -> Self {
        match self {
            Self::Surface => Self::RichSurface,
            Self::Glass => Self::RichGlass,
            Self::Water => Self::RichWater,
            Self::Sky => Self::RichSky,
            Self::Flock => Self::RichFlock,
            other => other,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Drawn {
    Shadow(u8),
    Early(bool),
    Solid(u8),
    Water,
    StillWater,
    Veil,
    Tint,
    Glass,
    Paint,
    Sky,
    Board,
    Splat,
    Speck,
    Trail,
    SpeckShadow,
    Copy,
    Finish,
    Contacts,
    SmoothContacts,
    Deepen,
    Shrink,
    Overlay,
    Quads,
}

#[derive(Clone, Copy, PartialEq)]
enum Blend {
    None,
    Alpha,
    Over,
    Filter,
    Add,
}

#[derive(Clone, Copy, PartialEq)]
enum Depth {
    None,
    Solid,
    Behind,
    Written,
    Shadow,
}

struct Plan {
    vertex: (Module, &'static str),
    fragment: Option<(Module, &'static str)>,
    source: Kind,
    look: Look,
    depth: Depth,
    blend: Blend,
    strip: bool,
}

pub(crate) struct Pipelines {
    gpu: Gpu,
    modules: [Option<JsValue>; SOURCES.len()],
    layouts: Vec<(Kind, JsValue)>,
    known: QuickMap<Drawn, Pipeline>,
    screen: String,
}

impl Blend {
    fn describe(self) -> Option<Object> {
        let rest = "one-minus-src-alpha";
        let [source, below, source_alpha, below_alpha] = match self {
            Self::None => return None,
            Self::Alpha => ["src-alpha", rest, "one", rest],
            Self::Over => ["one", rest, "one", rest],
            Self::Filter => ["zero", "src", "zero", "src-alpha"],
            Self::Add => ["one"; 4],
        };
        let part =
            |source: &str, below: &str| object([("srcFactor", source.into()), ("dstFactor", below.into())]);
        Some(object([
            ("color", part(source, below).into()),
            ("alpha", part(source_alpha, below_alpha).into()),
        ]))
    }
}

fn row(stride: usize, each: &str, fields: &[(u32, &str, u32)]) -> Object {
    let fields = fields.iter().map(|(place, format, offset)| {
        object([
            ("shaderLocation", (*place).into()),
            ("format", (*format).into()),
            ("offset", (*offset).into()),
        ])
    });
    object([
        ("arrayStride", (stride as u32).into()),
        ("stepMode", each.into()),
        ("attributes", list(fields).into()),
    ])
}

fn rows(drawn: Drawn, skinned: bool) -> Vec<Object> {
    let float = "float32x4";
    match drawn {
        Drawn::Sky | Drawn::Board | Drawn::Copy | Drawn::Finish | Drawn::Shrink | Drawn::Overlay => {
            Vec::new()
        }
        Drawn::Contacts | Drawn::SmoothContacts | Drawn::Deepen => Vec::new(),
        Drawn::Splat => vec![row(4, "instance", &[(0, "uint32", 0)])],
        Drawn::Speck | Drawn::Trail | Drawn::SpeckShadow => {
            vec![row(
                64,
                "instance",
                &[(0, float, 0), (1, float, 16), (2, float, 32), (3, float, 48)],
            )]
        }
        Drawn::Quads => {
            vec![row(
                32,
                "instance",
                &[(0, float, 0), (1, "uint16x4", 16), (2, "unorm16x4", 24)],
            )]
        }
        _ => {
            let vertex = [(0, "float32x3", 0), (1, "snorm16x2", 12), (2, "float32x2", 16)];
            let mut made = vec![
                row(VERTEX, "vertex", &vertex),
                row(4, "instance", &[(3, "uint32", 0)]),
            ];
            if skinned {
                made.push(row(
                    INFLUENCE,
                    "vertex",
                    &[(4, "uint16x4", 0), (5, "unorm16x4", 8)],
                ));
            }
            made
        }
    }
}

fn plan(drawn: Drawn) -> Plan {
    let mesh = |name| (Module::Mesh, name);
    let solid = Plan {
        vertex: mesh("meshVertex"),
        fragment: Some((Module::Surface, "surfaceFragment")),
        source: Kind::Material,
        look: Look::numbered(0),
        depth: Depth::Behind,
        blend: Blend::None,
        strip: false,
    };
    let over = |fragment, blend| Plan {
        fragment: Some(fragment),
        blend,
        ..solid
    };
    let screen = |fragment| Plan {
        vertex: (Module::Screen, "screenVertex"),
        fragment,
        ..solid
    };
    let passing = |fragment| Plan {
        source: Kind::Source,
        depth: Depth::None,
        ..screen(Some(fragment))
    };
    let flying = |vertex, fragment, depth, blend| Plan {
        vertex: (Module::Flock, vertex),
        fragment: Some((Module::Flock, fragment)),
        source: Kind::Swarm,
        look: Look::numbered(0),
        depth,
        blend,
        strip: true,
    };
    match drawn {
        Drawn::Shadow(index) => {
            let look = Look::numbered(index.into());
            Plan {
                vertex: mesh("shadowVertex"),
                fragment: look.cutout.then_some((Module::Surface, "holeFragment")),
                look,
                depth: Depth::Shadow,
                ..solid
            }
        }
        Drawn::Early(skinned) => Plan {
            vertex: mesh("earlyVertex"),
            fragment: None,
            look: Look {
                skinned,
                ..Look::numbered(0)
            },
            depth: Depth::Solid,
            ..solid
        },
        Drawn::Solid(index) => Plan {
            look: Look::numbered(index.into()),
            depth: Depth::Solid,
            ..solid
        },
        Drawn::Water => over((Module::Water, "waterFragment"), Blend::Alpha),
        Drawn::StillWater => over((Module::Water, "waterFragment"), Blend::None),
        Drawn::Veil => Plan {
            look: Look {
                veil: true,
                ..Look::numbered(0)
            },
            ..over((Module::Veil, "veilFragment"), Blend::Over)
        },
        Drawn::Tint => over((Module::Glass, "tintFragment"), Blend::Filter),
        Drawn::Glass => over((Module::Glass, "glassFragment"), Blend::Add),
        Drawn::Paint => over((Module::Surface, "paintFragment"), Blend::Alpha),
        Drawn::Sky => screen(Some((Module::Sky, "skyFragment"))),
        Drawn::Deepen => Plan {
            source: Kind::Deep,
            depth: Depth::Written,
            ..screen(Some((Module::Deepen, "deepenFragment")))
        },
        Drawn::Contacts => passing((Module::Contacts, "contactsFragment")),
        Drawn::SmoothContacts => passing((Module::Contacts, "smoothFragment")),
        Drawn::Finish => passing((Module::Screen, "finishFragment")),
        Drawn::Copy => passing((Module::Screen, "copyFragment")),
        Drawn::Shrink => passing((Module::Screen, "overlayFragment")),
        Drawn::Overlay => Plan {
            blend: Blend::Alpha,
            ..passing((Module::Screen, "overlayFragment"))
        },
        Drawn::Board => Plan {
            vertex: (Module::Screen, "boardVertex"),
            source: Kind::Source,
            strip: true,
            ..over((Module::Screen, "boardFragment"), Blend::Alpha)
        },
        Drawn::Splat => Plan {
            vertex: (Module::Splat, "splatVertex"),
            source: Kind::Cloud,
            strip: true,
            ..over((Module::Splat, "splatFragment"), Blend::Over)
        },
        Drawn::Speck => flying("speckVertex", "speckFragment", Depth::Behind, Blend::Over),
        Drawn::Trail => flying("trailVertex", "speckFragment", Depth::Behind, Blend::Over),
        Drawn::SpeckShadow => flying(
            "speckShadowVertex",
            "speckShadowFragment",
            Depth::Shadow,
            Blend::None,
        ),
        Drawn::Quads => Plan {
            vertex: (Module::Paint, "paintVertex"),
            source: Kind::Paint,
            depth: Depth::None,
            strip: true,
            ..over((Module::Paint, "paintFragment"), Blend::Alpha)
        },
    }
}

fn constants(module: Module, plan: &Plan, quality: &Quality, painted: bool) -> Object {
    let look = plan.look;
    let flag = |flag: bool| f64::from(u8::from(flag));
    let values = [
        flag(look.skinned),
        flag(look.cutout),
        flag(look.bumpy),
        f64::from(quality.shadow_cascades),
        f64::from(quality.shadow_taps),
        f64::from(quality.lamp_layers()),
        flag(look.layered),
        flag(quality.studio),
        flag(look.veil),
        flag(quality.roofs && !quality.studio),
        flag(quality.reflections > 0),
        flag(quality.mirror_scale > 0.0),
        flag(quality.lamp_shadows > 0),
        flag(painted),
        f64::from(quality.shafts.max(1)),
        f64::from(quality.motion_blur.max(1)),
    ];
    let made = object([]);
    for (index, value) in values.into_iter().enumerate() {
        if SOURCES[module as usize].contains(&format!("@id({index}) ")) {
            put(&made, &index.to_string(), &value.into());
        }
    }
    made
}

fn depth_of(depth: Depth, quality: &Quality) -> Option<Object> {
    let (format, compare, writes) = match depth {
        Depth::None => return None,
        Depth::Solid => (DEPTH, "greater-equal", true),
        Depth::Behind => (DEPTH, "greater-equal", false),
        Depth::Written => (DEPTH, "always", true),
        Depth::Shadow => (shadow_format(quality), "less-equal", true),
    };
    let made = object([
        ("format", format.into()),
        ("depthCompare", compare.into()),
        ("depthWriteEnabled", writes.into()),
    ]);
    if depth == Depth::Shadow {
        put(&made, "depthBias", &SHADOW_UNITS.into());
        put(&made, "depthBiasSlopeScale", &SHADOW_SLOPE.into());
    }
    Some(made)
}

impl Pipelines {
    pub fn new(gpu: &Gpu, screen: &str) -> Self {
        Self {
            gpu: gpu.clone(),
            modules: [const { None }; SOURCES.len()],
            layouts: Vec::new(),
            known: QuickMap::default(),
            screen: screen.to_owned(),
        }
    }

    pub fn forget(&mut self) {
        self.known.clear();
    }

    fn module(&mut self, module: Module) -> JsValue {
        let index = module as usize;
        let gpu = &self.gpu;
        let make = || gpu.create_shader_module(&object([("code", SOURCES[index].into())]));
        self.modules[index].get_or_insert_with(make).clone()
    }

    fn layout(&mut self, groups: &Groups, source: Kind) -> JsValue {
        if let Some((_, layout)) = self.layouts.iter().find(|(kind, _)| *kind == source) {
            return layout.clone();
        }
        let whole = [Kind::Frame, source, Kind::Things, Kind::Call];
        let kinds = if source == Kind::Paint {
            &[Kind::Paint][..]
        } else {
            &whole
        };
        let layouts = kinds.iter().map(|kind| groups.layout(*kind).clone());
        let desc = object([("bindGroupLayouts", list(layouts).into())]);
        let made = self.gpu.create_pipeline_layout(&desc);
        self.layouts.push((source, made.clone()));
        made
    }

    pub fn of(&mut self, groups: &Groups, quality: &Quality, drawn: Drawn) -> &Pipeline {
        if !self.known.contains_key(&drawn) {
            let made = self.make(groups, quality, drawn);
            self.known.insert(drawn, made);
        }
        &self.known[&drawn]
    }

    fn make(&mut self, groups: &Groups, quality: &Quality, drawn: Drawn) -> Pipeline {
        let mut plan = plan(drawn);
        let painted = drawn == Drawn::Paint;
        plan.look.bumpy |= painted && quality.normal_maps;
        if quality.occlusion || quality.soft_shadows || quality.shafts > 0 {
            plan.vertex.0 = plan.vertex.0.richly();
            plan.fragment = plan.fragment.map(|(module, name)| (module.richly(), name));
        }
        if plan.look.skinned {
            plan.vertex.0 = Module::Bones;
        }
        let mut stage = |(module, name): (Module, &str)| {
            object([
                ("module", self.module(module)),
                ("entryPoint", name.into()),
                ("constants", constants(module, &plan, quality, painted).into()),
            ])
        };
        let vertex = stage(plan.vertex);
        put(&vertex, "buffers", &list(rows(drawn, plan.look.skinned)));
        let fragment = plan.fragment.map(&mut stage);
        let on_screen = matches!(drawn, Drawn::Copy | Drawn::Finish | Drawn::Overlay | Drawn::Quads);
        let casts = plan.depth == Depth::Shadow || drawn == Drawn::Deepen;
        let format = if on_screen { self.screen.as_str() } else { PICTURE };
        let color = object([("format", format.into())]);
        if let Some(blend) = plan.blend.describe() {
            put(&color, "blend", &blend);
        }
        let samples = if casts || plan.depth == Depth::None {
            1
        } else {
            quality.samples
        };
        let desc = object([
            ("vertex", vertex.into()),
            (
                "primitive",
                object([(
                    "topology",
                    if plan.strip {
                        "triangle-strip"
                    } else {
                        "triangle-list"
                    }
                    .into(),
                )])
                .into(),
            ),
            ("multisample", object([("count", samples.into())]).into()),
        ]);
        if let Some(fragment) = &fragment {
            put(fragment, "targets", &list((!casts).then_some(color)));
            put(&desc, "fragment", fragment);
        } else if !casts {
            put(&color, "writeMask", &0.into());
            let nothing = object([
                ("module", self.module(Module::Screen)),
                ("entryPoint", "nothingFragment".into()),
                ("targets", list([color]).into()),
            ]);
            put(&desc, "fragment", &nothing);
        }
        if let Some(depth) = depth_of(plan.depth, quality) {
            put(&desc, "depthStencil", &depth);
        }
        let layout = self.layout(groups, plan.source);
        put(&desc, "layout", &layout);
        self.gpu.create_render_pipeline(&desc)
    }
}
