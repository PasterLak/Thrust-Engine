use crate::device::{Device, Target};
use crate::texture::Texture;
use thrust_core::Result;
use thrust_raster::Quality;
use thrust_raster::backend::{Filter, Pixels, TextureLayout};

pub(crate) struct Targets {
    pub inner: [u32; 2],
    pub output: [u32; 2],
    pub scene: Target,
    pub resolved: Option<Target>,
    pub picture: Texture,
    pub screen: Option<(Target, Texture)>,
}

pub(crate) struct Shadows {
    pub map: Texture,
    pub layers: Vec<Target>,
}

impl Targets {
    pub fn new(device: &Device, output: [u32; 2], quality: &Quality) -> Result<Self> {
        let output = output.map(|side| side.max(1));
        let inner = output.map(|side| ((side as f32 * quality.render_scale).round() as u32).max(1));
        let picture = |size, filter| device.texture(TextureLayout::plain(Pixels::Rgba8, size, filter, None));
        let color = picture(inner, Filter::Smooth)?;
        let (scene, resolved) = if quality.samples > 1 {
            let scene = device.picture_target(inner, None, true, quality.samples)?;
            (scene, Some(device.picture_target(inner, Some(&color), false, 1)?))
        } else {
            (device.picture_target(inner, Some(&color), true, 1)?, None)
        };
        let screen = if !device.has_window() && inner != output {
            let texture = picture(output, Filter::Exact)?;
            Some((device.picture_target(output, Some(&texture), false, 1)?, texture))
        } else {
            None
        };
        Ok(Self {
            inner,
            output,
            scene,
            resolved,
            picture: color,
            screen,
        })
    }

    pub fn finished(&self) -> &Target {
        self.resolved.as_ref().unwrap_or(&self.scene)
    }

    pub fn bytes(&self) -> usize {
        let resolved = self.resolved.as_ref().map_or(0, |target| target.bytes);
        let screen = self.screen.as_ref().map_or(0, |(_, texture)| texture.bytes);
        self.scene.bytes + resolved + self.picture.bytes + screen
    }

    pub fn delete(self, device: &Device) {
        device.delete_target(self.scene);
        if let Some(target) = self.resolved {
            device.delete_target(target);
        }
        if let Some((target, texture)) = self.screen {
            device.delete_target(target);
            device.delete_texture(texture);
        }
        device.delete_texture(self.picture);
    }
}

impl Shadows {
    pub fn new(device: &Device, quality: &Quality) -> Result<Self> {
        let pixels = if quality.shadow_side > 1024 {
            Pixels::Depth24
        } else {
            Pixels::Depth16
        };
        let layout = TextureLayout {
            layers: quality.shadow_cascades,
            ..TextureLayout::plain(pixels, [quality.shadow_side; 2], Filter::Compared, None)
        };
        let map = device.texture(layout)?;
        let layers = (0..quality.shadow_cascades).map(|layer| device.shadow_target(&map, layer));
        Ok(Self {
            layers: layers.collect::<Result<_>>()?,
            map,
        })
    }

    pub fn delete(self, device: &Device) {
        for target in self.layers {
            device.delete_target(target);
        }
        device.delete_texture(self.map);
    }
}
