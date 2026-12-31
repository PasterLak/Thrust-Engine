use crate::formats::{DEPTH, PICTURE, shadow_format};
use crate::raw::{list, object, put};
use crate::transfer::{Device, Gone, Image, ImageDesc};
use js_sys::Object;
use thrust_raster::Quality;
use wasm_bindgen::JsValue;

pub(crate) struct Shadows {
    pub side: u32,
    pub map: Image,
    pub plans: Vec<Object>,
    pub bytes: usize,
}

pub(crate) struct Room {
    pub picture: Image,
    pub plan: Object,
    many: Option<Image>,
    depth: Image,
    pub bytes: usize,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Keeping {
    pub goes_on: bool,
    pub stops: bool,
    pub depth: bool,
}

const CLEARED: Keeping = Keeping {
    goes_on: false,
    stops: false,
    depth: false,
};

pub(crate) struct Targets {
    pub inner: [u32; 2],
    pub output: [u32; 2],
    pub scene: Room,
    pub mirror: Option<Room>,
    pub film: Option<Room>,
}

pub(crate) fn area(size: [u32; 2]) -> usize {
    size[0] as usize * size[1] as usize * 4
}

fn share(size: [u32; 2], scale: f32) -> [u32; 2] {
    size.map(|side| ((side as f32 * scale).round() as u32).max(1))
}

pub(crate) fn drop_image(device: &Device, image: Image) {
    device.drop_later(Gone::Texture(image.raw));
}

impl Shadows {
    pub fn new(device: &Device, quality: &Quality, side: u32, count: u32) -> Self {
        let format = shadow_format(quality);
        let map = device.image(&ImageDesc {
            layers: count,
            dimension: "2d-array",
            ..ImageDesc::flat(format, [side; 2])
        });
        let layer = |layer: u32| {
            let view = map.raw.view(&object([
                ("dimension", "2d".into()),
                ("baseArrayLayer", layer.into()),
                ("arrayLayerCount", 1.into()),
            ]));
            plan(None, Some(depth(&view, 1.0, true)))
        };
        let texel = if format == DEPTH { 4 } else { 2 };
        Self {
            side,
            plans: (0..count).map(layer).collect(),
            bytes: side as usize * side as usize * count as usize * texel,
            map,
        }
    }

    pub fn delete(self, device: &Device) {
        drop_image(device, self.map);
    }
}

fn depth(view: &JsValue, clear: f32, kept: bool) -> Object {
    object([
        ("view", view.clone()),
        ("depthClearValue", clear.into()),
        ("depthLoadOp", "clear".into()),
        ("depthStoreOp", if kept { "store" } else { "discard" }.into()),
    ])
}

pub(crate) fn color(view: &JsValue, load: &str) -> Object {
    object([
        ("view", view.clone()),
        ("loadOp", load.into()),
        ("storeOp", "store".into()),
    ])
}

pub(crate) fn plan(color: Option<Object>, depth: Option<Object>) -> Object {
    let made = object([("colorAttachments", list(color).into())]);
    if let Some(depth) = depth {
        put(&made, "depthStencilAttachment", &depth);
    }
    made
}

impl Room {
    pub fn new(device: &Device, size: [u32; 2], quality: &Quality, deep: bool) -> Self {
        let samples = quality.samples;
        let passing = |format, shown| ImageDesc {
            samples,
            shown,
            ..ImageDesc::flat(format, size)
        };
        let mut made = Self {
            plan: Object::new(),
            picture: device.image(&ImageDesc::flat(PICTURE, size)),
            many: (samples > 1).then(|| device.image(&passing(PICTURE, false))),
            depth: device.image(&passing(DEPTH, deep)),
            bytes: area(size) * if samples > 1 { 1 + 2 * samples as usize } else { 2 },
        };
        made.plan = made.plan_for(CLEARED);
        made
    }

    pub fn plan_for(&self, keeping: Keeping) -> Object {
        let load = if keeping.goes_on { "load" } else { "clear" };
        let color = color(
            self.many.as_ref().map_or(&self.picture.view, |many| &many.view),
            load,
        );
        if self.many.is_some() && !keeping.stops {
            put(&color, "resolveTarget", &self.picture.view);
            put(&color, "storeOp", &"discard".into());
        }
        let depth = depth(&self.depth.view, 0.0, keeping.depth || keeping.stops);
        put(&depth, "depthLoadOp", &load.into());
        plan(Some(color), Some(depth))
    }

    pub fn deep(&self) -> &Image {
        &self.depth
    }

    pub fn is_many(&self) -> bool {
        self.many.is_some()
    }

    pub fn aim(&self) -> (&Object, [u32; 2]) {
        (&self.plan, self.picture.size)
    }

    pub fn delete(self, device: &Device) {
        for image in [Some(self.picture), self.many, Some(self.depth)]
            .into_iter()
            .flatten()
        {
            drop_image(device, image);
        }
    }
}

impl Targets {
    pub fn new(device: &Device, output: [u32; 2], quality: &Quality) -> Self {
        let output = output.map(|side| side.max(1));
        let inner = share(output, quality.render_scale);
        let scale = quality.mirror_scale;
        Self {
            inner,
            output,
            scene: Room::new(
                device,
                inner,
                quality,
                quality.occlusion || quality.motion_blur > 0,
            ),
            mirror: (scale > 0.0).then(|| Room::new(device, share(inner, scale), quality, false)),
            film: None,
        }
    }

    pub fn prepare_film(&mut self, device: &Device, size: [u32; 2], quality: &Quality) {
        if self.film.as_ref().is_some_and(|film| film.picture.size == size) {
            return;
        }
        if let Some(film) = self.film.take() {
            film.delete(device);
        }
        self.film = Some(Room::new(device, size, quality, false));
    }

    pub fn bytes(&self) -> usize {
        let others = [&self.mirror, &self.film].into_iter().flatten();
        self.scene.bytes + others.map(|room| room.bytes).sum::<usize>()
    }

    pub fn delete(self, device: &Device) {
        for room in [Some(self.scene), self.mirror, self.film].into_iter().flatten() {
            room.delete(device);
        }
    }
}
