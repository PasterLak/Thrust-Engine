use crate::formats::{format, is_blocks, row_bytes};
use crate::groups::{Groups, Part};
use crate::raw::{Gpu, RawBuffer, RawTexture, list, object};
use js_sys::{Array, Object};
use std::cell::{Cell, RefCell};
use thrust_core::bytemuck::{cast_slice, pod_collect_to_vec};
use thrust_core::{Error, Result};
use thrust_raster::backend::{BufferKind, Pixels, TextureLayout, pack_color};
use wasm_bindgen::JsValue;

const COPY_SOURCE: u32 = 1;
const COPY_TARGET: u32 = 2;
const SHOWN: u32 = 4;
const DRAWN: u32 = 16;
const BUFFER_TARGET: u32 = 8;

pub struct Buffer {
    pub(crate) raw: RawBuffer,
    pub(crate) number: u32,
    pub(crate) size: usize,
}

pub struct Texture {
    pub(crate) raw: RawTexture,
    pub(crate) view: JsValue,
    pub(crate) number: u32,
    pub(crate) pixels: Pixels,
    pub(crate) size: [u32; 2],
    pub(crate) bytes: usize,
}

pub(crate) struct Image {
    pub raw: RawTexture,
    pub view: JsValue,
    pub number: u32,
    pub size: [u32; 2],
}

pub(crate) struct ImageDesc {
    pub format: &'static str,
    pub size: [u32; 2],
    pub samples: u32,
    pub layers: u32,
    pub levels: u32,
    pub shown: bool,
    pub dimension: &'static str,
}

pub(crate) enum Gone {
    Buffer(RawBuffer),
    Texture(RawTexture),
}

pub(crate) struct Device {
    pub gpu: Gpu,
    pub groups: Groups,
    numbers: Cell<u32>,
    gone: RefCell<Vec<Gone>>,
}

impl ImageDesc {
    pub fn flat(format: &'static str, size: [u32; 2]) -> Self {
        Self {
            format,
            size,
            samples: 1,
            layers: 1,
            levels: 1,
            shown: false,
            dimension: "2d",
        }
    }
}

impl Buffer {
    pub(crate) fn part(&self, size: usize) -> Part<'_> {
        Part::Bytes(self.number, &self.raw, size)
    }
}

impl Texture {
    pub(crate) fn part(&self) -> Part<'_> {
        Part::View(self.number, &self.view)
    }
}

impl Image {
    pub fn part(&self) -> Part<'_> {
        Part::View(self.number, &self.view)
    }
}

pub(crate) fn sides(size: [u32; 3]) -> Array {
    list(size)
}

pub(crate) fn spot(texture: &RawTexture, level: u32, place: [u32; 3]) -> Object {
    object([
        ("texture", texture.clone().into()),
        ("mipLevel", level.into()),
        ("origin", list(place).into()),
    ])
}

impl Device {
    pub fn new(gpu: &Gpu) -> Self {
        Self {
            groups: Groups::new(gpu),
            gpu: gpu.clone(),
            numbers: Cell::new(1),
            gone: RefCell::default(),
        }
    }

    pub fn number(&self) -> u32 {
        self.numbers.replace(self.numbers.get().wrapping_add(1).max(1))
    }

    pub fn drop_later(&self, gone: Gone) {
        self.groups.forget();
        self.gone.borrow_mut().push(gone);
    }

    pub fn bury(&self) {
        for gone in self.gone.borrow_mut().drain(..) {
            match gone {
                Gone::Buffer(buffer) => buffer.destroy(),
                Gone::Texture(texture) => texture.destroy_texture(),
            }
        }
    }

    pub fn buffer(&self, kind: BufferKind, size: usize) -> Buffer {
        let usage = match kind {
            BufferKind::Vertices => 32,
            BufferKind::Indices => 16,
            BufferKind::Uniforms => 64,
        };
        let size = size.max(16).next_multiple_of(4);
        let raw = self.gpu.create_buffer(&object([
            ("size", (size as f64).into()),
            ("usage", (usage | BUFFER_TARGET).into()),
        ]));
        Buffer {
            raw,
            number: self.number(),
            size,
        }
    }

    pub fn write_buffer(&self, buffer: &Buffer, offset: usize, bytes: &[u8]) -> Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }
        if offset + bytes.len() > buffer.size || !offset.is_multiple_of(4) || !bytes.len().is_multiple_of(4) {
            return Err(Error::new("webgpu.memory", "a write does not fit its buffer"));
        }
        self.gpu.queue().write_buffer(&buffer.raw, offset as f64, bytes);
        Ok(())
    }

    pub fn image(&self, desc: &ImageDesc) -> Image {
        let [width, height] = desc.size;
        let raw = self.gpu.create_texture(&object([
            ("format", desc.format.into()),
            ("size", sides([width, height, desc.layers]).into()),
            ("sampleCount", desc.samples.into()),
            ("mipLevelCount", desc.levels.into()),
            (
                "usage",
                (if desc.samples > 1 {
                    if desc.shown { DRAWN | SHOWN } else { DRAWN }
                } else {
                    DRAWN | SHOWN | COPY_SOURCE | COPY_TARGET
                })
                .into(),
            ),
        ]));
        Image {
            view: raw.view(&object([("dimension", desc.dimension.into())])),
            raw,
            number: self.number(),
            size: desc.size,
        }
    }

    pub fn texture(&self, layout: &TextureLayout) -> Result<Texture> {
        let [width, height] = layout.size;
        let raw = self.gpu.create_texture(&object([
            ("format", format(layout.pixels).into()),
            ("size", sides([width, height, 1]).into()),
            ("mipLevelCount", layout.levels.into()),
            ("usage", (SHOWN | COPY_TARGET).into()),
        ]));
        let bytes = layout.bytes();
        let texture = Texture {
            view: raw.view(&object([])),
            raw,
            number: self.number(),
            pixels: layout.pixels,
            size: layout.size,
            bytes: if layout.pixels == Pixels::Sky {
                bytes / 3
            } else {
                bytes
            },
        };
        for level in 0..layout.data.map_or(0, |_| layout.levels) {
            let start = layout.pixels.bytes_before(layout.size, level);
            let length = layout.pixels.level_bytes(layout.size, level);
            let part = layout.data.and_then(|data| data.get(start..start + length));
            let part =
                part.ok_or_else(|| Error::new("webgpu.memory", "a texture is shorter than its size"))?;
            let [width, height] = layout.size.map(|side| (side >> level).max(1) as usize);
            self.upload(&texture, level, [0, 0, width, height], part);
        }
        Ok(texture)
    }

    pub fn write_texture(
        &self,
        texture: &Texture,
        level: u32,
        place: [usize; 4],
        bytes: &[u8],
    ) -> Result<()> {
        let [x, y, width, height] = place;
        let most = texture.size.map(|side| (side >> level).max(1) as usize);
        let wanted = texture.pixels.level_bytes([width as u32, height as u32], 0);
        let fits = x + width <= most[0] && y + height <= most[1] && bytes.len() == wanted;
        if !fits || is_blocks(texture.pixels) {
            return Err(Error::new("webgpu.memory", "a write does not fit its texture"));
        }
        self.upload(texture, level, place, bytes);
        Ok(())
    }

    fn upload(&self, texture: &Texture, level: u32, place: [usize; 4], bytes: &[u8]) {
        let [x, y, width, height] = place.map(|side| side as u32);
        let block = if is_blocks(texture.pixels) { 4 } else { 1 };
        let packed: Vec<u8> = if texture.pixels == Pixels::Sky {
            let colors: Vec<[f32; 3]> = pod_collect_to_vec(bytes);
            let words: Vec<u32> = colors.into_iter().map(pack_color).collect();
            cast_slice(&words).to_vec()
        } else {
            Vec::new()
        };
        let bytes = if packed.is_empty() { bytes } else { &packed };
        let layout = object([
            ("bytesPerRow", (row_bytes(texture.pixels, width) as u32).into()),
            ("rowsPerImage", height.div_ceil(block).into()),
        ]);
        let size = [width.next_multiple_of(block), height.next_multiple_of(block), 1];
        let place = spot(&texture.raw, level, [x, y, 0]);
        self.gpu
            .queue()
            .write_texture(&place, bytes, &layout, &sides(size));
    }
}
