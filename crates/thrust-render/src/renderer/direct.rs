use super::Renderer;
use super::passes::{Declaring, image, plain};
use super::shaders::Shader;
use crate::frame::{FrameData, PushData};
use crate::loading::Scene;
use crate::roofs::Roofs;
use crate::settings::Lighting;
use crate::sun_pages::SunPages;
use crate::targets::FOG_SIZE;
use thrust_core::Result;
use thrust_gpu::{Gpu, Resource, Usage};

const DIRECT: u32 = 1 << 13;
const SHADOW_RAYS: u32 = 1 << 14;

impl Renderer {
    pub fn lights_directly(&self) -> bool {
        let flat = self.settings.panini <= 0.0;
        let single = flat && !self.headset && !self.composed && self.studio.is_none();
        let able = self.pipelines.clusters.is_some() && single && !self.paths.wanted;
        let drawn = self.scene.as_ref().is_some_and(Scene::rasterizes);
        able && drawn && self.settings.lighting != Lighting::Traced
    }

    pub(super) fn casts_rays(&self) -> bool {
        !self.lights_directly() || self.settings.uses_rays()
    }

    pub(super) fn steps_plainly(&self) -> bool {
        self.scene.as_ref().is_some_and(|scene| scene.rayless) || self.rooms.is_none() && !self.casts_rays()
    }

    fn maps_sun(&self) -> bool {
        self.rooms.is_none() && self.settings.maps_shadows() && self.lights_directly()
    }

    pub(super) fn bounces_on_screen(&self) -> bool {
        self.settings.global_illumination > 0 && self.rooms.is_none() && self.lights_directly()
    }

    pub(super) fn sun_pages(&self) -> Option<&SunPages> {
        self.sun.as_ref().filter(|_| self.maps_sun())
    }

    pub(super) fn roof_map(&self) -> Option<&Roofs> {
        self.roofs.as_ref().filter(|_| self.maps_sun())
    }

    pub(super) fn apply_direct(&mut self, gpu: &mut Gpu, data: &mut FrameData) -> Result<()> {
        if !self.lights_directly() {
            return Ok(());
        }
        data.features |= DIRECT;
        if self.rooms.is_some() {
            let wanted = self.settings.maps_shadows();
            if let Some(rooms) = &mut self.rooms {
                if wanted {
                    rooms.shadows.aim(gpu, data)?;
                } else {
                    rooms.shadows.forget();
                }
            }
            return Ok(());
        }
        if self.settings.traces_shadows() {
            data.features |= SHADOW_RAYS;
        }
        if !self.settings.maps_shadows() {
            return Ok(());
        }
        if self.sun.is_none() {
            self.sun = Some(SunPages::new(gpu)?);
            self.roofs = Some(Roofs::new(gpu)?);
        }
        if let Some(sun) = &mut self.sun {
            sun.aim(gpu, data)?;
            data.sun = gpu.address(sun.work)?;
        }
        if let Some(roofs) = &mut self.roofs {
            roofs.aim(data);
            data.roofs = gpu.address(roofs.work)?;
        }
        Ok(())
    }

    pub(super) fn declare_roofs(&self, declaring: &mut Declaring<'_>, data: &FrameData, frame: u64) {
        let roofs = self.roof_map();
        if !roofs.map_or(data.reset != 0, |roofs| roofs.due) {
            return;
        }
        let (shelter, groups) = (image(self.targets.shelter), self.targets.shelter_groups(true));
        let pass = declaring
            .compute("shelter", Shader::ShelterPlain, plain(frame), groups)
            .writes(Usage::Compute, &[shelter]);
        if let Some(roofs) = roofs {
            pass.reads(Usage::Compute, &[image(roofs.map)]);
        }
    }

    pub(super) fn declare_direct(&self, declaring: &mut Declaring<'_>, data: &FrameData, frame: u64) {
        let (t, f) = (&self.targets, &self.targets.frame);
        let (now, before) = self.history();
        let maps = self
            .sun_pages()
            .map(|sun| [image(sun.atlas), Resource::Buffer(sun.work)]);
        if self.settings.volumetric_light {
            let fog = if self.settings.traces_shadows() {
                Shader::Fog
            } else {
                Shader::FogPlain
            };
            let fog = declaring
                .tracing("fog", fog, plain(frame), FOG_SIZE.map(|side| side / 8))
                .reads(Usage::Compute, &[image(t.fog[before])])
                .writes(Usage::Compute, &[image(t.fog[now])]);
            if let Some(maps) = &maps {
                fog.reads(Usage::Compute, maps);
            }
            declaring
                .compute("fog_sum", Shader::FogSum, plain(frame), [16, 9])
                .reads(Usage::Compute, &[image(t.fog[now])])
                .writes(Usage::Compute, &[image(t.fog_sum)]);
        }
        let (half, moments) = (t.light_history, t.moments);
        if self.bounces_on_screen() {
            let old = [half[before], moments[before], t.resolved[before], f.drawn_depth];
            declaring
                .compute(
                    "bounce",
                    Shader::Bounce,
                    plain(frame),
                    data.size.map(|side| side.div_ceil(16)),
                )
                .reads(Usage::Compute, &old.map(image))
                .reads(Usage::Compute, &[Resource::Buffer(self.exposure)])
                .writes(Usage::Compute, &[half[now], moments[now]].map(image));
        }
        let stores = self.sprites.is_some() || data.particle_count > 0 || data.debug != 0;
        let push = PushData {
            source: u32::from(stores),
            ..plain(frame)
        };
        let size = data.size.map(|side| side.div_ceil(8));
        let shade = if self.settings.uses_rays() {
            Shader::Shade
        } else {
            Shader::ShadePlain
        };
        let mut shade = declaring
            .tracing("shade", shade, push, size)
            .reads(
                Usage::Compute,
                &[image(t.fog_sum), Resource::Buffer(self.exposure)],
            )
            .writes(Usage::Compute, &[t.depth[now], f.motion, f.hdr].map(image));
        if let Some(clusters) = self.clusters() {
            let drawn = [
                Resource::Buffer(clusters.work),
                image(f.visibility),
                image(f.drawn_depth),
            ];
            shade = shade.reads(Usage::Compute, &drawn);
        }
        if let Some(maps) = &maps {
            shade = shade.reads(Usage::Compute, maps);
        }
        if self.bounces_on_screen() {
            shade = shade.reads(Usage::Compute, &[half[now], moments[now]].map(image));
        }
        if stores {
            shade.writes(Usage::Compute, &[t.normals[now], f.albedo, f.material].map(image));
        }
    }
}
