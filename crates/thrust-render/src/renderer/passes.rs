#[cfg(all(feature = "dlss", windows))]
use super::projection::view_matrices;
use super::{MAX_PASS_IMAGES, Renderer};
use crate::frame::{FrameData, PushData};
use crate::targets::{FOG_SIZE, Sea};
use crate::tracks::Tracks;
use thrust_core::Result;
use thrust_core::bytemuck::{self, Zeroable, bytes_of};
use thrust_gpu::{Commands, Dispatch, ImageId, Resource};

pub(super) struct Pass<'a> {
    pub name: &'static str,
    pub shader: usize,
    pub groups: [u32; 2],
    pub push: PushData,
    pub reads: &'a [ImageId],
    pub writes: &'a [ImageId],
}

impl Renderer {
    pub(super) fn record(&self, commands: &mut Commands<'_>, data: &FrameData, frame: u64) -> Result<()> {
        let t = &self.targets;
        let (now, before) = ((self.index & 1) as usize, (self.index & 1 ^ 1) as usize);
        let internal = data.size.map(|side| side.div_ceil(8));
        let output = self.output.map(|side| side.div_ceil(8));
        let plain = PushData {
            frame,
            ..PushData::zeroed()
        };
        let (depth, normals, history) = (t.depth[now], t.normals[now], t.light_history[now]);
        let old = [
            t.depth[before],
            t.normals[before],
            t.moments[before],
            t.light_history[before],
        ];
        self.animate(commands, &plain, data.instance_count)?;
        if let Some(sea) = &t.sea {
            self.sea(commands, &plain, sea)?;
        }
        let complete = data.reset != 0;
        let mut waves = [t.shelter; 4];
        if let Some(sea) = &t.sea {
            waves[1..].copy_from_slice(&sea.waves);
        }
        let mut run = |pass: Pass<'_>| self.dispatch(commands, &pass);
        run(Pass {
            name: "shelter",
            shader: 11,
            groups: t.shelter_groups(complete),
            push: plain,
            reads: &[],
            writes: &[t.shelter],
        })?;
        if complete {
            run(Pass {
                name: "cloud_noise",
                shader: 17,
                groups: t.noise_groups(),
                push: plain,
                reads: &[],
                writes: &[t.cloud_noise],
            })?;
        }
        run(Pass {
            name: "sky",
            shader: 0,
            groups: t.sky_groups(complete),
            push: plain,
            reads: &[t.cloud_noise],
            writes: &[t.sky],
        })?;
        run(Pass {
            name: "gbuffer",
            shader: 1,
            groups: internal,
            push: plain,
            reads: &waves,
            writes: &[depth, normals, t.albedo, t.material, t.motion],
        })?;
        run(Pass {
            name: "windows",
            shader: 18,
            groups: internal,
            push: plain,
            reads: &[depth, t.sky, t.shelter],
            writes: &[normals, t.albedo, t.material],
        })?;
        commands.generate_mips("sky_mips", t.sky);
        let mut run = |pass: Pass<'_>| self.dispatch(commands, &pass);
        run(Pass {
            name: "lighting",
            shader: 2,
            groups: internal,
            push: plain,
            reads: &[
                depth, normals, t.material, t.motion, t.sky, t.shelter, old[0], old[1], old[3],
            ],
            writes: &[t.light],
        })?;
        run(Pass {
            name: "fog",
            shader: 12,
            groups: FOG_SIZE.map(|side| side / 8),
            push: plain,
            reads: &[t.sky, t.fog[before]],
            writes: &[t.fog[now]],
        })?;
        run(Pass {
            name: "fog_sum",
            shader: 13,
            groups: [16, 9],
            push: plain,
            reads: &[t.fog[now]],
            writes: &[t.fog_sum],
        })?;
        run(Pass {
            name: "temporal",
            shader: 3,
            groups: internal,
            push: plain,
            reads: &[depth, normals, t.motion, t.light, old[0], old[1], old[2], old[3]],
            writes: &[t.filter_a, t.moments[now]],
        })?;
        let chain = [
            (t.filter_a, history, 1, 0),
            (history, t.filter_b, 2, 1),
            (t.filter_b, t.filter_a, 4, 1),
            (t.filter_a, t.filter_b, 8, 0),
            (t.filter_b, t.filter_a, 16, 0),
        ];
        let guides = t.guides.filter(|_| self.reconstructing());
        let steps = if guides.is_some() { 1 } else { chain.len() };
        for (source, target, step_size, filter_shadow) in chain.into_iter().take(steps) {
            let push = PushData {
                frame,
                source: source.slot(),
                target: target.slot(),
                step_size,
                filter_shadow,
            };
            let reads = &[depth, normals, t.moments[now], source];
            run(Pass {
                name: "filter",
                shader: 4,
                groups: internal,
                push,
                reads,
                writes: &[target],
            })?;
        }
        let light = if guides.is_some() { t.light } else { t.filter_a };
        let lit = PushData {
            source: light.slot(),
            ..plain
        };
        let mut composed = [t.hdr; 5];
        if let Some(guides) = guides {
            composed[1..].copy_from_slice(&guides);
        }
        run(Pass {
            name: "compose",
            shader: 5,
            groups: internal,
            push: lit,
            reads: &[
                depth, normals, t.albedo, t.material, light, t.sky, t.shelter, t.fog_sum, old[0], old[3],
            ],
            writes: &composed[..if guides.is_some() { 5 } else { 1 }],
        })?;
        match (self.dlss_size, t.upscaler_depth) {
            (Some(_), Some(target)) => {
                let push = PushData {
                    target: target.slot(),
                    ..plain
                };
                run(Pass {
                    name: "dlss_inputs",
                    shader: 14,
                    groups: internal,
                    push,
                    reads: &[depth],
                    writes: &[target],
                })?;
                self.run_dlss(commands, data, target, now)?;
            }
            _ => run(Pass {
                name: "upscale",
                shader: 6,
                groups: output,
                push: plain,
                reads: &[t.hdr, depth, t.depth[before], t.motion, t.resolved[before]],
                writes: &[t.resolved[now]],
            })?,
        }
        self.record_paths(commands, data, &plain, t.resolved[now])?;
        commands.generate_mips("bloom_mips", t.resolved[now]);
        let exposure = Resource::Buffer(self.exposure);
        commands.dispatch(&Dispatch {
            name: "exposure",
            pipeline: self.pipelines[7],
            push: bytes_of(&plain),
            groups: [1, 1],
            reads: &[Resource::Image(t.resolved[now]), Resource::Image(t.depth[now])],
            writes: &[exposure],
        })?;
        let picture = self.record_lens(commands, data, &plain, [t.depth[now], t.resolved[now]])?;
        commands.dispatch(&Dispatch {
            name: "post",
            pipeline: self.pipelines[8],
            push: bytes_of(&lit),
            groups: output,
            reads: &[
                Resource::Image(t.resolved[now]),
                Resource::Image(picture),
                Resource::Image(t.depth[now]),
                Resource::Image(t.normals[now]),
                Resource::Image(t.shelter),
                Resource::Image(t.sky),
                exposure,
            ],
            writes: &[Resource::Image(self.screen())],
        })?;
        match (self.neural_size, t.neural) {
            (Some(size), Some(images)) => self.run_neural(commands, data, size, images, plain),
            _ => Ok(()),
        }
    }

    #[cfg(all(feature = "dlss", windows))]
    fn run_neural(
        &self,
        commands: &mut Commands<'_>,
        data: &FrameData,
        size: [u32; 2],
        [color, motion, output]: [ImageId; 3],
        push: PushData,
    ) -> Result<()> {
        let screen = Resource::Image(self.screen());
        let [color_image, motion_image, output_image] = [color, motion, output].map(Resource::Image);
        commands.dispatch(&Dispatch {
            name: "neural_inputs",
            pipeline: self.pipelines[15],
            push: bytes_of(&push),
            groups: size.map(|extent| extent.div_ceil(8)),
            reads: &[screen, Resource::Image(self.targets.motion)],
            writes: &[color_image, motion_image],
        })?;
        commands.neural(&thrust_gpu::NeuralInputs {
            color,
            motion,
            output,
            size,
            strength: self.settings.neural_strength,
            style: self.settings.neural_style,
            reset: data.reset != 0,
        })?;
        commands.dispatch(&Dispatch {
            name: "neural_resolve",
            pipeline: self.pipelines[16],
            push: bytes_of(&push),
            groups: self.output.map(|extent| extent.div_ceil(8)),
            reads: &[color_image, output_image],
            writes: &[screen],
        })
    }

    #[cfg(not(all(feature = "dlss", windows)))]
    fn run_neural(
        &self,
        _: &mut Commands<'_>,
        _: &FrameData,
        _: [u32; 2],
        _: [ImageId; 3],
        _: PushData,
    ) -> Result<()> {
        Ok(())
    }

    #[cfg(all(feature = "dlss", windows))]
    fn run_dlss(
        &self,
        commands: &mut Commands<'_>,
        data: &FrameData,
        depth: ImageId,
        now: usize,
    ) -> Result<()> {
        commands.dlss(&thrust_gpu::DlssInputs {
            color: self.targets.hdr,
            depth,
            motion: self.targets.motion,
            output: self.targets.resolved[now],
            size: data.size,
            jitter: [-data.jitter.x, -data.jitter.y],
            milliseconds: data.delta * 1000.0,
            reset: data.reset != 0,
            guides: self.targets.guides.filter(|_| self.reconstructing()).map(
                |[diffuse, specular, normals, hit_distance]| {
                    let [world_to_view, view_to_clip] = view_matrices(data);
                    thrust_gpu::DlssGuides {
                        diffuse,
                        specular,
                        normals,
                        hit_distance,
                        world_to_view,
                        view_to_clip,
                    }
                },
            ),
        })
    }

    #[cfg(not(all(feature = "dlss", windows)))]
    fn run_dlss(&self, _: &mut Commands<'_>, _: &FrameData, _: ImageId, _: usize) -> Result<()> {
        Ok(())
    }

    fn sea(&self, commands: &mut Commands<'_>, plain: &PushData, sea: &Sea) -> Result<()> {
        for step_size in [0, 1] {
            self.dispatch(
                commands,
                &Pass {
                    name: "sea",
                    shader: 19,
                    groups: [256, 3],
                    push: PushData { step_size, ..*plain },
                    reads: &[],
                    writes: &sea.work,
                },
            )?;
        }
        self.dispatch(
            commands,
            &Pass {
                name: "sea",
                shader: 20,
                groups: [32, 96],
                push: *plain,
                reads: &sea.work,
                writes: &sea.waves,
            },
        )?;
        for image in sea.waves {
            commands.generate_mips("sea_mips", image);
        }
        Ok(())
    }

    fn animate(&self, commands: &mut Commands<'_>, plain: &PushData, instances: u32) -> Result<()> {
        let Some(scene) = &self.scene else { return Ok(()) };
        let (animated, previous) = (Resource::Buffer(scene.animated), Resource::Buffer(scene.previous));
        let run = |commands: &mut Commands<'_>,
                   name,
                   shader: usize,
                   push: &PushData,
                   groups,
                   writes: &[Resource]| {
            commands.dispatch(&Dispatch {
                name,
                pipeline: self.pipelines[shader],
                push: bytes_of(push),
                groups: [groups, 1],
                reads: &[],
                writes,
            })
        };
        if let Some(pending) = scene.tracks.as_ref().and_then(Tracks::pending) {
            let push = PushData {
                source: pending.slot,
                ..*plain
            };
            run(commands, "trample", 21, &push, pending.groups, &[])?;
            if pending.fresh {
                commands.rebuild_blas("trample_build", pending.blas);
            } else {
                commands.refit_blas("trample_refit", &[pending.blas]);
            }
        }
        run(
            commands,
            "animate",
            9,
            plain,
            instances.div_ceil(64),
            &[animated, previous],
        )?;
        for (index, groups) in scene
            .deform_groups
            .iter()
            .enumerate()
            .filter(|(_, groups)| **groups > 0)
        {
            let push = PushData {
                source: index as u32,
                target: commands.frame_slot() as u32,
                ..*plain
            };
            run(commands, "deform", 10, &push, *groups, &[])?;
        }
        commands.refit_blas("refit", &scene.flexible);
        commands.build_tlas("tlas");
        Ok(())
    }

    pub(super) fn dispatch(&self, commands: &mut Commands<'_>, pass: &Pass<'_>) -> Result<()> {
        let fill = |ids: &[ImageId], slots: &mut [Resource; MAX_PASS_IMAGES]| {
            for (slot, id) in slots.iter_mut().zip(ids) {
                *slot = Resource::Image(*id);
            }
            ids.len()
        };
        let mut reads = [Resource::Image(self.screen()); MAX_PASS_IMAGES];
        let mut writes = reads;
        let (read_count, write_count) = (fill(pass.reads, &mut reads), fill(pass.writes, &mut writes));
        commands.dispatch(&Dispatch {
            name: pass.name,
            pipeline: self.pipelines[pass.shader],
            push: bytemuck::bytes_of(&pass.push),
            groups: pass.groups,
            reads: &reads[..read_count],
            writes: &writes[..write_count],
        })
    }
}
