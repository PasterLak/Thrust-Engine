use crate::cascades::{Cascade, Eye};
use crate::device::{Buffer, BufferKind, Device};
use crate::lamps::{CELLS, LampData, slices};
use crate::sky::SkyLight;
use crate::texture::{Filter, Pixels, Texture, TextureLayout};
use thrust_core::Result;
use thrust_core::bytemuck::{Pod, Zeroable};
use thrust_core::math::{Mat4, Vec2, Vec3};
use thrust_scene::{Environment, Sky, View};

pub(crate) const CASCADES: usize = 4;
pub(crate) const NEAR: f32 = 0.1;
pub(crate) const FAR: f32 = 6000.0;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct FrameData {
    view_projection: Mat4,
    cascades: [Mat4; CASCADES],
    ambient: [[f32; 4]; 4],
    splits: [f32; CASCADES],
    cascade_texels: [f32; CASCADES],
    eye: Vec3,
    time: f32,
    right: Vec3,
    tan_x: f32,
    up: Vec3,
    tan_y: f32,
    forward: Vec3,
    exposure: f32,
    light: Vec3,
    night: f32,
    light_color: Vec3,
    cloud_cover: f32,
    sun: Vec3,
    snow: f32,
    moon: Vec3,
    wetness: f32,
    wind_heading: [f32; 2],
    wind: f32,
    mist: f32,
    size: Vec2,
    cell_scale: f32,
    cell_bias: f32,
    rain: f32,
    snowfall: f32,
    shadow_texel: f32,
    padding: f32,
}

pub(crate) struct FrameCopy {
    pub frame: Buffer,
    pub lamps: Buffer,
    pub cells: Texture,
}

pub(crate) struct FrameInput<'a> {
    pub view: &'a View,
    pub environment: &'a Environment,
    pub sky: &'a Sky,
    pub light: &'a SkyLight,
    pub eye: &'a Eye,
    pub cascades: &'a [Option<Cascade>; CASCADES],
    pub exposure: f32,
    pub size: [u32; 2],
    pub shadow_side: u32,
}

impl FrameData {
    pub fn new(input: &FrameInput) -> Self {
        let (eye, sky, environment) = (input.eye, input.sky, input.environment);
        let mut data = Self::zeroed();
        for (index, cascade) in input.cascades.iter().enumerate() {
            if let Some(cascade) = cascade {
                data.cascades[index] = cascade.matrix;
                data.splits[index] = cascade.end;
                data.cascade_texels[index] = cascade.texel;
            }
        }
        let covered = environment.rain.max(environment.snowfall * 0.8);
        let [cell_scale, cell_bias] = slices();
        Self {
            view_projection: eye.matrix(NEAR, FAR),
            ambient: input.light.ambient.map(|color| color.extend(0.0).to_array()),
            eye: eye.place,
            time: input.view.time,
            right: eye.right,
            tan_x: eye.tan[0],
            up: eye.up,
            tan_y: eye.tan[1],
            forward: eye.forward,
            exposure: input.exposure,
            light: sky.light,
            night: sky.night,
            light_color: sky.light_color,
            cloud_cover: environment.cloud_cover + (0.97 - environment.cloud_cover) * covered,
            sun: sky.sun,
            snow: environment.snow,
            moon: sky.moon,
            wetness: environment.wetness,
            wind_heading: environment.wind_heading,
            wind: environment.wind,
            mist: environment.mist,
            size: Vec2::new(input.size[0] as f32, input.size[1] as f32),
            cell_scale,
            cell_bias,
            rain: environment.rain,
            snowfall: environment.snowfall,
            shadow_texel: 1.0 / input.shadow_side as f32,
            ..data
        }
    }
}

impl FrameCopy {
    pub fn new(device: &Device, lamp_layers: u32) -> Result<Self> {
        let size = [(CELLS[0] * CELLS[2]) as u32, CELLS[1] as u32 * lamp_layers];
        let cells = TextureLayout::plain(Pixels::Cells, size, Filter::Exact, None);
        Ok(Self {
            frame: device.buffer(BufferKind::Uniforms, size_of::<FrameData>(), true)?,
            lamps: device.buffer(BufferKind::Uniforms, size_of::<LampData>(), true)?,
            cells: device.texture(cells)?,
        })
    }

    pub fn delete(self, device: &Device) {
        device.delete_buffer(self.frame);
        device.delete_buffer(self.lamps);
        device.delete_texture(self.cells);
    }

    pub fn bytes(&self) -> usize {
        self.frame.size() + self.lamps.size() + self.cells.bytes
    }
}
