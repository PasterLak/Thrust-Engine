use crate::formats::{DEPTH, PICTURE};
use crate::groups::{Kind, Part};
use crate::raw::{Group, object};
use crate::targets::{Room, Shadows, area, color, drop_image, plan};
use crate::transfer::{Device, Image, ImageDesc};
use js_sys::Object;
use std::rc::Rc;
use thrust_raster::Quality;
use wasm_bindgen::JsValue;

const SMALL: [u32; 2] = [4; 2];
const FACES: u32 = 6;
const SLICES: [u32; FACES as usize] = [0, 1, 3, 2, 4, 5];

pub(crate) struct Samplers {
    pub repeated: JsValue,
    pub smooth: JsValue,
    pub compared: JsValue,
}

pub(crate) struct Nothing {
    pub flat: Image,
    pub cube: Image,
    pub depth: Image,
    pub layers: Image,
}

pub(crate) struct Probe {
    pub side: u32,
    pub room: Room,
    pub map: Image,
    pub steps: Vec<Vec<(Object, Rc<Group>)>>,
}

pub(crate) struct Extras {
    pub lamps: Option<Shadows>,
    pub probe: Option<Probe>,
}

impl Samplers {
    pub fn new(device: &Device, quality: &Quality) -> Self {
        let make = |mode: &str, anisotropy: f32| {
            object([
                ("minFilter", "linear".into()),
                ("magFilter", "linear".into()),
                ("mipmapFilter", "linear".into()),
                ("addressModeU", mode.into()),
                ("addressModeV", mode.into()),
                ("maxAnisotropy", anisotropy.clamp(1.0, 16.0).floor().into()),
            ])
        };
        let compared = object([
            ("minFilter", "linear".into()),
            ("magFilter", "linear".into()),
            ("compare", "less-equal".into()),
        ]);
        Self {
            repeated: device.gpu.create_sampler(&make("repeat", quality.anisotropy)),
            smooth: device.gpu.create_sampler(&make("clamp-to-edge", 1.0)),
            compared: device.gpu.create_sampler(&compared),
        }
    }
}

impl Nothing {
    pub fn new(device: &Device) -> Self {
        let flat = |format| ImageDesc::flat(format, SMALL);
        Self {
            flat: device.image(&flat(PICTURE)),
            cube: device.image(&ImageDesc {
                layers: FACES,
                dimension: "cube",
                ..flat(PICTURE)
            }),
            depth: device.image(&flat(DEPTH)),
            layers: device.image(&ImageDesc {
                dimension: "2d-array",
                ..flat(DEPTH)
            }),
        }
    }

    pub fn source(&self, device: &Device, samplers: &Samplers, [picture, depth]: [Part; 2]) -> Rc<Group> {
        let parts = [
            (0, Part::Sampler(&samplers.smooth)),
            (1, picture),
            (2, depth),
            (3, self.flat.part()),
        ];
        device.groups.find(Kind::Source, &parts)
    }
}

impl Probe {
    fn new(device: &Device, side: u32, quality: &Quality, nothing: &Nothing, samplers: &Samplers) -> Self {
        let levels = side.ilog2().saturating_sub(1).max(1);
        let map = device.image(&ImageDesc {
            layers: FACES,
            levels,
            dimension: "cube",
            ..ImageDesc::flat(PICTURE, [side; 2])
        });
        let view = |face: u32, level: u32| {
            map.raw.view(&object([
                ("dimension", "2d".into()),
                ("baseArrayLayer", face.into()),
                ("arrayLayerCount", 1.into()),
                ("baseMipLevel", level.into()),
                ("mipLevelCount", 1.into()),
            ]))
        };
        let step = |face: u32, level: u32| {
            let above = view(face, level - 1);
            let source = nothing.source(
                device,
                samplers,
                [Part::View(device.number(), &above), nothing.depth.part()],
            );
            (plan(Some(color(&view(face, level), "clear")), None), source)
        };
        let steps = SLICES.map(|face| (1..levels).map(|level| step(face, level)).collect());
        Self {
            side,
            room: Room::new(device, [side; 2], quality, false),
            steps: steps.into(),
            map,
        }
    }

    pub fn slice(face: usize) -> u32 {
        SLICES[face]
    }

    fn bytes(&self) -> usize {
        self.room.bytes + area([self.side; 2]) * 8
    }
}

impl Extras {
    pub fn new(device: &Device, quality: &Quality, nothing: &Nothing, samplers: &Samplers) -> Self {
        let (faces, side) = (quality.lamp_shadows, quality.lamp_shadow_side);
        let round = quality.reflections;
        Self {
            lamps: (faces > 0).then(|| Shadows::new(device, quality, side, faces)),
            probe: (round > 0).then(|| Probe::new(device, round, quality, nothing, samplers)),
        }
    }

    pub fn bytes(&self) -> usize {
        self.lamps.as_ref().map_or(0, |lamps| lamps.bytes) + self.probe.as_ref().map_or(0, Probe::bytes)
    }

    pub fn delete(self, device: &Device) {
        if let Some(lamps) = self.lamps {
            lamps.delete(device);
        }
        if let Some(probe) = self.probe {
            probe.room.delete(device);
            drop_image(device, probe.map);
        }
    }
}
