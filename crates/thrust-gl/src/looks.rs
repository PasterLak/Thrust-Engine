use crate::backend::{MOST_LAYERS, OpenGl};
use crate::device::{Device, Target, Unit};
use crate::texture::Texture;
use thrust_core::{Error, Result};
use thrust_raster::Quality;
use thrust_raster::backend::{Aim, Filter, Pixels, TextureLayout};

pub(crate) struct Looks {
    depth: Option<(Target, Texture)>,
    contacts: Option<[(Target, Texture); 2]>,
    small: [u32; 2],
}

impl Looks {
    pub fn new(device: &Device, inner: [u32; 2], quality: &Quality) -> Result<Self> {
        let small = inner.map(|side| side.div_ceil(2));
        let depth = if quality.occlusion || quality.motion_blur > 0 {
            let layout = TextureLayout::plain(Pixels::Depth24, inner, Filter::Exact, None);
            let map = device.texture(layout)?;
            Some((device.depth_target(&map)?, map))
        } else {
            None
        };
        let contact = || {
            let map = device.texture(TextureLayout::plain(Pixels::Rgba8, small, Filter::Exact, None))?;
            Ok((device.picture_target(small, Some(&map), false, 1)?, map))
        };
        let contacts = if quality.occlusion {
            Some([contact()?, contact()?])
        } else {
            None
        };
        Ok(Self {
            depth,
            contacts,
            small,
        })
    }

    fn all(&self) -> impl Iterator<Item = &(Target, Texture)> {
        self.depth.iter().chain(self.contacts.iter().flatten())
    }

    pub fn bytes(&self) -> usize {
        self.all().map(|(_, map)| map.bytes).sum()
    }

    pub fn delete(self, device: &Device) {
        let contacts = self.contacts.into_iter().flatten();
        for (target, map) in self.depth.into_iter().chain(contacts) {
            device.delete_target(target);
            device.delete_texture(map);
        }
    }

    pub fn keep_depth(&self, device: &Device, scene: &Target, size: [u32; 2]) {
        if let Some((target, map)) = &self.depth {
            device.copy_depth(scene, target, size);
            device.bind_texture(Unit::Depth, map);
        }
    }
}

impl OpenGl {
    pub(crate) fn prepare_looks(&mut self) -> Result<()> {
        if self.targets.looks.is_none() {
            let looks = Looks::new(&self.device, self.targets.inner, &self.quality)?;
            self.targets.looks = Some(looks);
        }
        Ok(())
    }

    pub(crate) fn find_contacts(&mut self) {
        let (device, targets, programs) = (&self.device, &self.targets, &self.programs);
        let Some(looks) = &targets.looks else {
            return;
        };
        let Some([(first, rough), (second, smooth)]) = &looks.contacts else {
            return;
        };
        looks.keep_depth(device, &targets.scene, targets.inner);
        device.write_color(true);
        device.blend(false);
        device.scissor(None);
        device.without_attributes(0..6);
        device.depth_state(false, false, None);
        device.begin(Some(first), looks.small, false, false);
        device.use_program(&programs.contacts);
        device.draw_screen();
        device.begin(Some(second), looks.small, false, false);
        device.bind_texture(Unit::Occlusion, rough);
        device.use_program(&programs.smooth_contacts);
        device.draw_screen();
        device.bind_texture(Unit::Occlusion, smooth);
        device.begin(Some(&targets.scene), targets.inner, false, false);
    }

    pub(crate) fn aim_at(&mut self, aim: Aim) -> Result<()> {
        self.aim = aim;
        let Some(layer) = aim.layer else {
            return Ok(());
        };
        if layer.size != self.targets.output {
            return Err(Error::new(
                "raster.eyes",
                "the layer has another size than the picture",
            ));
        }
        if self.layers.iter().any(|(known, _)| *known == layer) {
            return Ok(());
        }
        if self.layers.len() == MOST_LAYERS {
            let (_, oldest) = self.layers.remove(0);
            self.device.delete_target(oldest);
        }
        let target = self.device.layer_target(layer)?;
        self.layers.push((layer, target));
        Ok(())
    }
}
