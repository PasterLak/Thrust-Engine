use crate::device::{Device, Target};
use crate::looks::Looks;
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
    pub mirror: Option<Mirror>,
    pub film: Option<Mirror>,
    pub looks: Option<Looks>,
    pub on_screen: bool,
}

pub(crate) struct Mirror {
    pub size: [u32; 2],
    pub scene: Target,
    pub resolved: Option<Target>,
    pub picture: Texture,
}

pub(crate) struct Shadows {
    pub map: Texture,
    pub layers: Vec<Target>,
}

fn scene_targets(
    device: &Device,
    size: [u32; 2],
    picture: &Texture,
    samples: u32,
    kept_depth: bool,
) -> Result<(Target, Option<Target>)> {
    if samples == 1 {
        return Ok((device.picture_target(size, Some(picture), true, 1)?, None));
    }
    if let Some(scene) = (!kept_depth)
        .then(|| device.tile_target(size, picture, samples))
        .flatten()
    {
        return Ok((scene, None));
    }
    let scene = device.picture_target(size, None, true, samples)?;
    Ok((scene, Some(device.picture_target(size, Some(picture), false, 1)?)))
}

impl Targets {
    pub fn new(device: &Device, output: [u32; 2], quality: &Quality) -> Result<Self> {
        let output = output.map(|side| side.max(1));
        let inner = output.map(|side| ((side as f32 * quality.render_scale).round() as u32).max(1));
        let picture = |size, filter| device.texture(TextureLayout::plain(Pixels::Rgba8, size, filter, None));
        let color = picture(inner, Filter::Smooth)?;
        let kept = quality.occlusion || quality.motion_blur > 0;
        let (scene, resolved) = scene_targets(device, inner, &color, quality.samples, kept)?;
        let screen = if !device.has_window() {
            let texture = picture(output, Filter::Exact)?;
            Some((device.picture_target(output, Some(&texture), false, 1)?, texture))
        } else {
            None
        };
        let mirror = if quality.mirror_scale > 0.0 {
            Some(Mirror::new(device, inner, quality)?)
        } else {
            None
        };
        Ok(Self {
            on_screen: false,
            looks: None,
            mirror,
            film: None,
            inner,
            output,
            scene,
            resolved,
            picture: color,
            screen,
        })
    }

    pub fn finished(&self) -> &Target {
        match &self.screen {
            Some((target, _)) if self.on_screen => target,
            _ => self.resolved.as_ref().unwrap_or(&self.scene),
        }
    }

    pub fn bytes(&self) -> usize {
        let resolved = self.resolved.as_ref().map_or(0, |target| target.bytes);
        let screen = self.screen.as_ref().map_or(0, |(_, texture)| texture.bytes);
        self.scene.bytes
            + resolved
            + self.picture.bytes
            + screen
            + self.looks.as_ref().map_or(0, Looks::bytes)
            + self.mirror.as_ref().map_or(0, Mirror::bytes)
            + self.film.as_ref().map_or(0, Mirror::bytes)
    }

    pub fn delete(self, device: &Device) {
        if let Some(looks) = self.looks {
            looks.delete(device);
        }
        device.delete_target(self.scene);
        if let Some(target) = self.resolved {
            device.delete_target(target);
        }
        if let Some((target, texture)) = self.screen {
            device.delete_target(target);
            device.delete_texture(texture);
        }
        device.delete_texture(self.picture);
        for mirror in [self.mirror, self.film].into_iter().flatten() {
            mirror.delete(device);
        }
    }
}

impl Mirror {
    fn new(device: &Device, inner: [u32; 2], quality: &Quality) -> Result<Self> {
        let size = inner.map(|side| ((side as f32 * quality.mirror_scale).round() as u32).max(1));
        Self::sized(device, size, quality.samples)
    }

    pub fn sized(device: &Device, size: [u32; 2], samples: u32) -> Result<Self> {
        let layout = TextureLayout::plain(Pixels::Rgba8, size, Filter::Smooth, None);
        let picture = device.texture(layout)?;
        let (scene, resolved) = scene_targets(device, size, &picture, samples, false)?;
        Ok(Self {
            size,
            scene,
            resolved,
            picture,
        })
    }

    fn bytes(&self) -> usize {
        let resolved = self.resolved.as_ref().map_or(0, |target| target.bytes);
        self.scene.bytes + resolved + self.picture.bytes
    }

    pub fn delete(self, device: &Device) {
        device.delete_target(self.scene);
        if let Some(target) = self.resolved {
            device.delete_target(target);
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
        Self::with(device, pixels, quality.shadow_side, quality.shadow_cascades)
    }

    pub fn with(device: &Device, pixels: Pixels, side: u32, count: u32) -> Result<Self> {
        let layout = TextureLayout {
            layers: count,
            ..TextureLayout::plain(pixels, [side; 2], Filter::Compared, None)
        };
        let map = device.texture(layout)?;
        let layers = (0..count).map(|layer| device.shadow_target(&map, layer));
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
