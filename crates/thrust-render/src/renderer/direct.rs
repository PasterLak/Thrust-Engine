use super::Renderer;
use super::passes::{Declaring, image, plain};
use super::record::Work;
use super::shaders::Shader;
use crate::frame::{FrameData, PushData};
use crate::loading::Scene;
use crate::settings::Lighting;
use crate::shadows::{ROOFS, Shadows, VIEWS};
use crate::targets::FOG_SIZE;
use thrust_core::Result;
use thrust_core::bytemuck::bytes_of;
use thrust_gpu::{Commands, Gpu, Groups, MeshDraw, Raster, Resource, Usage};
use thrust_graph::Graph;

const DIRECT: u32 = 1 << 13;
const SHADOW_RAYS: u32 = 1 << 14;
const NAMES: [&str; VIEWS] = ["shadow_near", "shadow_middle", "shadow_far", "roofs"];

impl Renderer {
    pub fn lights_directly(&self) -> bool {
        let single = !self.headset && !self.composed && self.studio.is_none();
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

    pub fn shadow_range(&mut self, range: [f32; 2]) {
        self.shadow_range = range;
    }

    pub(super) fn maps(&self) -> Option<&Shadows> {
        self.shadows
            .as_ref()
            .filter(|_| self.rooms.is_none() && self.settings.maps_shadows() && self.lights_directly())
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
        if self.shadows.is_none() {
            self.shadows = Some(Shadows::new(gpu)?);
        }
        if let Some(shadows) = &mut self.shadows {
            shadows.aim(data, self.shadow_range);
            data.shadows = gpu.address(shadows.work)?;
        }
        Ok(())
    }

    pub(super) fn declare_shadows(&self, graph: &mut Graph<Work>, data: &FrameData, frame: u64) {
        let (Some(shadows), Some(scene), Some(clusters)) = (self.maps(), &self.scene, self.clusters()) else {
            return;
        };
        if shadows.due().next().is_none() {
            return;
        }
        let work = [Resource::Buffer(shadows.work)];
        let seen = [
            Resource::Buffer(scene.animated),
            Resource::Buffer(clusters.work),
            Resource::Vertices,
        ];
        graph
            .pass("clear", Work::ClearShadows)
            .writes(Usage::Transfer, &work);
        let stages = [
            Groups::Count([data.instance_count.div_ceil(64), 1]),
            Groups::Indirect(shadows.work, 0),
        ];
        for (source, groups) in (0..).zip(stages) {
            let casters = Work::Dispatch {
                shader: Shader::Casters,
                push: PushData {
                    source,
                    ..plain(frame)
                },
                groups,
            };
            graph
                .pass("casters", casters)
                .reads(Usage::Indirect, &work)
                .reads(Usage::Compute, &seen)
                .writes(Usage::Compute, &work);
        }
        for view in shadows.due() {
            graph
                .pass(NAMES[view], Work::Shadow(view as u32, frame))
                .reads(Usage::Indirect, &work)
                .reads(Usage::Shade, &work)
                .reads(Usage::Shade, &seen)
                .writes(Usage::Target, &[image(shadows.maps[view])]);
        }
    }

    pub(super) fn declare_roofs(&self, declaring: &mut Declaring<'_>, data: &FrameData, frame: u64) {
        let maps = self.maps();
        if !maps.map_or(data.reset != 0, |maps| maps.due().any(|view| view == ROOFS)) {
            return;
        }
        let (shelter, groups) = (image(self.targets.shelter), self.targets.shelter_groups(true));
        let pass = declaring
            .compute("shelter", Shader::ShelterPlain, plain(frame), groups)
            .writes(Usage::Compute, &[shelter]);
        if let Some(maps) = maps {
            pass.reads(Usage::Compute, &[image(maps.maps[ROOFS])]);
        }
    }

    pub(super) fn declare_direct(&self, declaring: &mut Declaring<'_>, data: &FrameData, frame: u64) {
        let (t, f) = (&self.targets, &self.targets.frame);
        let (now, before) = self.history();
        let maps = self.maps().map(|shadows| shadows.maps.map(image));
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
        if stores {
            shade.writes(Usage::Compute, &[t.normals[now], f.albedo, f.material].map(image));
        }
    }

    pub(super) fn draw_shadow(
        &self,
        commands: &mut Commands<'_>,
        name: &'static str,
        view: u32,
        frame: u64,
    ) -> Result<()> {
        let (Some(shadows), Some(pipelines)) = (self.maps(), self.pipelines.shadows) else {
            return Ok(());
        };
        let offsets = Shadows::draws(view as usize);
        let draws: [_; 2] = std::array::from_fn(|list| MeshDraw {
            pipeline: pipelines[list],
            arguments_offset: offsets[list],
        });
        let push = PushData {
            source: view,
            ..plain(frame)
        };
        commands.raster(&Raster {
            name,
            color: None,
            depth: shadows.maps[view as usize],
            size: Shadows::size(view as usize),
            clear: true,
            push: bytes_of(&push),
            arguments: shadows.work,
            draws: &draws,
        })
    }
}
