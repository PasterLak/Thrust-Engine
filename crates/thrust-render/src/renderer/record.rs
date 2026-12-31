use super::Renderer;
#[cfg(all(feature = "dlss", windows))]
use super::projection::view_matrices;
use super::shaders::Shader;
use crate::backdrops::NO_BACKDROP;
use crate::clusters::ClusterBuffers;
use crate::frame::{FrameData, PushData};
use crate::quads::QuadPush;
use crate::ruts::Press;
use crate::soil::{self, Soil};
use crate::sprites::Layer;
use thrust_core::Result;
use thrust_core::bytemuck::bytes_of;
use thrust_gpu::{BlasId, Commands, Dispatch, Drawing, Groups, ImageId, MeshDraw, PipelineId, Raster};

#[derive(Clone, Copy)]
pub(super) enum Work {
    Dispatch {
        shader: Shader,
        push: PushData,
        groups: Groups,
    },
    Effect {
        push: PushData,
        pipeline: PipelineId,
        groups: [u32; 2],
    },
    ClearRaster,
    ClearRoofs,
    Roofs(u64),
    ClearSun,
    SunPages(u64),
    Draw {
        push: PushData,
    },
    Deform {
        push: PushData,
    },
    Skin {
        push: PushData,
    },
    SkinRefit,
    Soil {
        push: PushData,
    },
    SoilShapes,
    SpawnParticles {
        push: PushData,
    },
    ParticleBoxes,
    DrawParticles {
        push: PushData,
        vertices: u32,
    },
    DrawLines {
        push: PushData,
        pipeline: PipelineId,
        screen: ImageId,
        vertices: u32,
    },
    Mips(ImageId),
    SeaMips,
    Boards {
        push: PushData,
        eye: usize,
    },
    Refit,
    RefitOne(BlasId),
    Rebuild(BlasId),
    BuildScene,
    Dlss {
        eye: usize,
        output: ImageId,
        reset: bool,
    },
    Enlarge,
    Neural,
    ClearRoomShadows,
    RoomShadows(u64),
    Quads(QuadPush, u32, bool, ImageId),
    Sprites(Layer),
    Ruts(Press),
}

impl Renderer {
    fn pipeline(&self, shader: Shader, data: &FrameData) -> Result<PipelineId> {
        let lit = data.lamp_node_count + data.steady_lamps > 0;
        let listens = self
            .scene
            .as_ref()
            .is_some_and(|scene| scene.textures.notes_levels());
        let marked = data.decal_node_count > 0;
        let fair = data.rainbow <= 0.0
            && data.backdrop == NO_BACKDROP
            && data.globe_count == 0
            && self.own_air.is_none();
        let dry = data.rain <= 0.0 && data.snowfall <= 0.0 && data.tracks == 0;
        let quiet = match shader {
            Shader::Gbuffer => !marked && !listens,
            Shader::Compose | Shader::Shade | Shader::ShadePlain => !marked && !listens && !lit,
            Shader::Lighting | Shader::LightingShared | Shader::LightingPlain => {
                !marked && !lit && data.plume_count + data.smoke_count == 0
            }
            Shader::Post => dry && data.debug == 0,
            _ => false,
        };
        let calm = (quiet && fair).then(|| self.pipelines.quiet(shader)).flatten();
        calm.map_or_else(|| self.pipelines.compute(shader), Ok)
    }

    pub(super) fn record(
        &self,
        commands: &mut Commands<'_>,
        name: &'static str,
        work: &Work,
        data: &FrameData,
    ) -> Result<()> {
        match work {
            Work::Dispatch { shader, push, groups } => commands.dispatch(&Dispatch {
                name,
                pipeline: self.pipeline(*shader, data)?,
                push: bytes_of(push),
                groups: *groups,
            }),
            Work::Effect {
                push,
                pipeline,
                groups,
            } => commands.dispatch(&Dispatch {
                name,
                pipeline: *pipeline,
                push: bytes_of(push),
                groups: Groups::Count(*groups),
            }),
            Work::ClearRaster => match self.clusters() {
                Some(clusters) => {
                    commands.clear_buffer(clusters.work, clusters.closeness())?;
                    commands.write_buffer(clusters.work, bytes_of(&clusters.head(self.lights_directly())))
                }
                None => Ok(()),
            },
            Work::ClearRoofs => match self.roof_map() {
                Some(roofs) => commands.write_buffer(roofs.work, roofs.head()),
                None => Ok(()),
            },
            Work::ClearSun => match self.sun_pages() {
                Some(sun) => commands.write_buffer(sun.work, sun.head()),
                None => Ok(()),
            },
            Work::ClearRoomShadows => match self.room_shadows() {
                Some(shadows) => match shadows.buffers {
                    Some((work, _)) => commands.write_buffer(work, shadows.head()),
                    None => Ok(()),
                },
                None => Ok(()),
            },
            Work::RoomShadows(frame) => self.draw_room_shadows(commands, name, *frame),
            Work::Roofs(frame) => self.draw_roofs(commands, name, *frame),
            Work::SunPages(frame) => self.draw_sun_pages(commands, name, *frame),
            Work::Draw { push } => self.draw(commands, name, push, data),
            Work::Deform { push } => self.deform(commands, name, push),
            Work::Skin { push } => {
                let jobs = self.scene.iter().flat_map(|scene| &scene.actors.jobs);
                let target = commands.frame_slot() as u32;
                let jobs = jobs.map(|job| {
                    let push = PushData {
                        source: job.record,
                        target,
                        step_size: job.active,
                        ..*push
                    };
                    (push, [job.groups, 1])
                });
                commands.dispatch_each(name, self.pipelines.compute(Shader::Skin)?, jobs);
                Ok(())
            }
            Work::Soil { push } => {
                let soil = self.scene.as_ref().and_then(|scene| scene.soil.as_ref());
                let jobs = (0..soil.map_or(0, Soil::jobs))
                    .map(|source| (PushData { source, ..*push }, [soil::GROUPS, 1]));
                commands.dispatch_each(name, self.pipelines.compute(Shader::Soil)?, jobs);
                Ok(())
            }
            Work::SoilShapes => {
                if let Some(soil) = self.scene.as_ref().and_then(|scene| scene.soil.as_ref()) {
                    commands.rebuild_shapes("soil_build", &soil.builds);
                    commands.refit_blas("soil_refit", &soil.refits);
                }
                Ok(())
            }
            Work::SkinRefit => {
                if let Some(scene) = &self.scene {
                    commands.refit_blas(name, &scene.actors.refits);
                    if let Some(shape) = scene.actors.rebuild {
                        commands.rebuild_blas("skin_rebuild", shape);
                    }
                }
                Ok(())
            }
            Work::SpawnParticles { push } => {
                let spawns = self.scene.iter().flat_map(|scene| scene.particles.spawns());
                let jobs = spawns.map(|(source, groups)| (PushData { source, ..*push }, [groups, 1]));
                commands.dispatch_each(name, self.pipelines.compute(Shader::ParticleSpawn)?, jobs);
                Ok(())
            }
            Work::DrawParticles { push, vertices } => {
                commands.draw(&Drawing {
                    name,
                    pipeline: self.pipelines.particles,
                    color: self.targets.frame.hdr,
                    size: data.size,
                    clear: false,
                    push: bytes_of(push),
                    vertices: *vertices,
                    instances: 1,
                });
                Ok(())
            }
            Work::DrawLines {
                push,
                pipeline,
                screen,
                vertices,
            } => {
                commands.draw(&Drawing {
                    name,
                    pipeline: *pipeline,
                    color: *screen,
                    size: self.output,
                    clear: false,
                    push: bytes_of(push),
                    vertices: *vertices,
                    instances: 1,
                });
                Ok(())
            }
            Work::ParticleBoxes => {
                if let Some(scene) = &self.scene
                    && let Some(shape) = scene.particles.extras.traced
                {
                    commands.build_boxes(name, shape, data.particle_count);
                }
                Ok(())
            }
            Work::Mips(image) => {
                commands.generate_mips(name, *image);
                Ok(())
            }
            Work::SeaMips => {
                for image in self.targets.sea.iter().flat_map(|sea| sea.waves) {
                    commands.generate_mips(name, image);
                }
                Ok(())
            }
            Work::Boards { push, eye } => {
                let jobs = self.boards.jobs(*eye, *push);
                commands.dispatch_each(name, self.pipelines.compute(Shader::Boards)?, jobs);
                Ok(())
            }
            Work::Refit => {
                if let Some(scene) = &self.scene {
                    commands.refit_blas(name, &scene.stirred);
                    for shape in &scene.reshaped {
                        commands.rebuild_blas("reshape", *shape);
                    }
                }
                Ok(())
            }
            Work::RefitOne(shape) => {
                commands.refit_blas(name, &[*shape]);
                Ok(())
            }
            Work::Rebuild(shape) => {
                commands.rebuild_blas(name, *shape);
                Ok(())
            }
            Work::BuildScene => {
                commands.build_tlas(name, data.instance_count);
                Ok(())
            }
            Work::Dlss { eye, output, reset } => self.run_dlss(commands, data, (*eye, *output, *reset)),
            Work::Enlarge => self.run_upscaler(commands, name, data),
            Work::Neural => self.run_neural(commands, data),
            Work::Quads(push, instances, clear, screen) => {
                commands.draw(&Drawing {
                    name,
                    pipeline: self.pipelines.quads(self.settings.paper_white.is_some()),
                    color: *screen,
                    size: self.output,
                    clear: *clear,
                    push: bytes_of(push),
                    vertices: 6,
                    instances: *instances,
                });
                Ok(())
            }
            Work::Sprites(layer) => {
                commands.draw(&Drawing {
                    name,
                    pipeline: self.pipelines.sprites[usize::from(layer.covers)],
                    color: self.targets.frame.hdr,
                    size: data.size,
                    clear: false,
                    push: bytes_of(&layer.push),
                    vertices: 6,
                    instances: layer.count,
                });
                Ok(())
            }
            Work::Ruts(press) => {
                commands.draw(&Drawing {
                    name,
                    pipeline: self.pipelines.ruts[usize::from(press.fades)],
                    color: press.picture,
                    size: press.size,
                    clear: press.clear,
                    push: bytes_of(&press.push),
                    vertices: 6,
                    instances: press.count,
                });
                Ok(())
            }
        }
    }

    fn draw(
        &self,
        commands: &mut Commands<'_>,
        name: &'static str,
        push: &PushData,
        data: &FrameData,
    ) -> Result<()> {
        let (Some(clusters), Some(pipelines)) = (self.clusters(), self.pipelines.clusters) else {
            return Ok(());
        };
        let offsets = ClusterBuffers::draws(push.source);
        let draws: [_; 2] = std::array::from_fn(|list| MeshDraw {
            pipeline: pipelines[list],
            arguments_offset: offsets[list],
        });
        commands.raster(&Raster {
            name,
            color: Some(self.targets.frame.visibility),
            depth: self.targets.frame.drawn_depth,
            size: data.size,
            clear: push.source == 0,
            push: bytes_of(push),
            arguments: clusters.work,
            draws: &draws,
        })
    }

    fn deform(&self, commands: &mut Commands<'_>, name: &'static str, push: &PushData) -> Result<()> {
        let scene = self.scene.iter();
        let work = scene.flat_map(|scene| scene.poses.iter().zip(&scene.deform_groups));
        for (index, (_, groups)) in work.enumerate().filter(|(_, (pose, _))| pose.stale > 0) {
            let push = PushData {
                source: index as u32,
                target: commands.frame_slot() as u32,
                ..*push
            };
            commands.dispatch(&Dispatch {
                name,
                pipeline: self.pipelines.compute(Shader::Deform)?,
                push: bytes_of(&push),
                groups: Groups::Count([*groups, 1]),
            })?;
        }
        Ok(())
    }

    #[cfg(all(feature = "dlss", windows))]
    fn run_neural(&self, commands: &mut Commands<'_>, data: &FrameData) -> Result<()> {
        let [color, motion, output] = self.targets.frame.neural;
        commands.neural(&thrust_gpu::NeuralInputs {
            color,
            motion,
            output,
            size: data.neural_size,
            strength: self.settings.neural_strength,
            style: self.settings.neural_style,
            reset: data.reset != 0,
        })
    }

    #[cfg(not(all(feature = "dlss", windows)))]
    fn run_neural(&self, _: &mut Commands<'_>, _: &FrameData) -> Result<()> {
        Ok(())
    }

    #[cfg(all(feature = "dlss", windows))]
    fn run_dlss(
        &self,
        commands: &mut Commands<'_>,
        data: &FrameData,
        (eye, output, reset): (usize, ImageId, bool),
    ) -> Result<()> {
        let targets = &self.targets;
        let [diffuse, specular, normals, hit_distance] = targets.frame.guides;
        commands.dlss(&thrust_gpu::DlssInputs {
            color: targets.frame.hdr,
            depth: targets.frame.upscaler_depth,
            motion: targets.frame.motion,
            output,
            size: data.size,
            jitter: [-data.jitter.x, -data.jitter.y],
            milliseconds: data.delta * 1000.0,
            reset,
            eye,
            guides: self.reconstructing().then(|| {
                let [world_to_view, view_to_clip] = view_matrices(data);
                thrust_gpu::DlssGuides {
                    diffuse,
                    specular,
                    normals,
                    hit_distance,
                    world_to_view,
                    view_to_clip,
                }
            }),
        })
    }

    #[cfg(not(all(feature = "dlss", windows)))]
    fn run_dlss(&self, _: &mut Commands<'_>, _: &FrameData, _: (usize, ImageId, bool)) -> Result<()> {
        Ok(())
    }
}
