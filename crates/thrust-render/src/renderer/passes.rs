use super::Renderer;
use super::eyes::SecondEye;
use super::panes::MAX_PANES;
use super::record::Work;
use super::shaders::Shader;
use crate::backdrops::NO_BACKDROP;
use crate::frame::{FrameData, PushData};
use crate::targets::{FOG_SIZE, Sea};
use crate::tracks::Tracks;
use thrust_core::bytemuck::Zeroable;
use thrust_gpu::{Groups, ImageId, Resource, Usage};
use thrust_graph::{Graph, PassBuilder};

pub(super) fn plain(frame: u64) -> PushData {
    PushData {
        frame,
        ..PushData::zeroed()
    }
}

pub(super) fn image(id: ImageId) -> Resource {
    Resource::Image(id)
}

pub(super) fn images<const N: usize>(ids: [ImageId; N]) -> [Resource; N] {
    ids.map(Resource::Image)
}

pub(super) struct Declaring<'a> {
    pub graph: &'a mut Graph<Work>,
    pub world: [Resource; 10 + MAX_PANES],
}

impl Declaring<'_> {
    pub fn compute(
        &mut self,
        name: &'static str,
        shader: Shader,
        push: PushData,
        groups: [u32; 2],
    ) -> PassBuilder<'_, Work> {
        let groups = Groups::Count(groups);
        self.graph.pass(name, Work::Dispatch { shader, push, groups })
    }

    pub fn tracing(
        &mut self,
        name: &'static str,
        shader: Shader,
        push: PushData,
        groups: [u32; 2],
    ) -> PassBuilder<'_, Work> {
        let world = self.world;
        self.compute(name, shader, push, groups)
            .reads(Usage::Compute, &world)
    }
}

impl Renderer {
    pub(super) fn declare(&mut self, frames: &[FrameData], addresses: &[u64]) {
        let (data, frame) = (&frames[0], addresses[0]);
        let mut graph = std::mem::take(&mut self.graph);
        graph.begin();
        self.declare_scene(&mut graph, data, frame);
        self.declare_raster(&mut graph, frame);
        let targets = &self.targets;
        let waves = targets.sea.map_or([targets.shelter; 3], |sea| sea.waves);
        let [animated, previous] = self.scene.as_ref().map_or([Resource::Scene; 2], |scene| {
            [scene.animated, scene.previous].map(Resource::Buffer)
        });
        let screens = std::array::from_fn::<_, MAX_PANES, _>(|index| {
            image(self.panes.get(index).map_or(targets.sky, SecondEye::screen))
        });
        let mut declaring = Declaring {
            graph: &mut graph,
            world: [
                Resource::Scene,
                Resource::Shapes,
                Resource::Vertices,
                animated,
                previous,
                image(targets.sky),
                image(targets.shelter),
                image(waves[0]),
                image(waves[1]),
                image(waves[2]),
                screens[0],
                screens[1],
                screens[2],
                screens[3],
            ],
        };
        self.declare_surroundings(&mut declaring, data, frame);
        for (index, (data, frame)) in frames.iter().zip(addresses).enumerate() {
            self.for_eye(index, |renderer| {
                renderer.declare_surface(&mut declaring, data, *frame);
                let light = renderer.declare_light(&mut declaring, data, *frame);
                renderer.declare_output(&mut declaring, data, *frame, light);
            });
        }
        self.declare_panes(&mut declaring, frames, addresses);
        self.declare_sheet(&mut declaring, frame);
        self.graph = graph;
    }

    fn declare_scene(&self, graph: &mut Graph<Work>, data: &FrameData, frame: u64) {
        let Some(scene) = &self.scene else { return };
        let push = plain(frame);
        let animated = Resource::Buffer(scene.animated);
        let places = [animated, Resource::Buffer(scene.previous)];
        let run = |shader, push, groups: u32| Work::Dispatch {
            shader,
            push,
            groups: Groups::Count([groups, 1]),
        };
        if let Some(pending) = scene.tracks.as_ref().and_then(Tracks::pending) {
            let push = PushData {
                source: pending.slot,
                ..push
            };
            graph
                .pass("trample", run(Shader::Trample, push, pending.groups))
                .writes(Usage::Compute, &[Resource::Vertices]);
            let (name, work) = if pending.fresh {
                ("trample_build", Work::Rebuild(pending.blas))
            } else {
                ("trample_refit", Work::RefitOne(pending.blas))
            };
            graph
                .pass(name, work)
                .reads(Usage::Build, &[Resource::Vertices])
                .writes(Usage::Build, &[Resource::Shapes]);
        }
        let mut written = [animated, places[1], animated];
        if let Some(clusters) = self.clusters() {
            written[2] = Resource::Buffer(clusters.work);
            graph
                .pass("clear", Work::ClearRaster)
                .writes(Usage::Transfer, &written[2..]);
        }
        let groups = data.instance_count.div_ceil(64);
        graph
            .pass("animate", run(Shader::Animate, push, groups))
            .writes(Usage::Compute, &written);
        if !scene.flexible.is_empty() {
            graph
                .pass("deform", Work::Deform { push })
                .writes(Usage::Compute, &[Resource::Vertices]);
            graph
                .pass("refit", Work::Refit)
                .reads(Usage::Build, &[Resource::Vertices])
                .writes(Usage::Build, &[Resource::Shapes]);
        }
        if !scene.actors.jobs.is_empty() {
            graph
                .pass("skin", Work::Skin { push })
                .writes(Usage::Compute, &[Resource::Vertices]);
            graph
                .pass("skin_refit", Work::SkinRefit)
                .reads(Usage::Build, &[Resource::Vertices])
                .writes(Usage::Build, &[Resource::Shapes]);
        }
        graph
            .pass("tlas", Work::BuildScene)
            .reads(Usage::Build, &[animated, Resource::Shapes])
            .writes(Usage::Build, &[Resource::Scene]);
    }

    fn declare_surroundings(&self, declaring: &mut Declaring<'_>, data: &FrameData, frame: u64) {
        let (t, push, complete) = (&self.targets, plain(frame), data.reset != 0);
        if let Some(sea) = &t.sea {
            declare_sea(declaring, sea, push);
        }
        declaring
            .compute("shelter", Shader::Shelter, push, t.shelter_groups(complete))
            .reads(
                Usage::Compute,
                &[Resource::Scene, Resource::Shapes, Resource::Vertices],
            )
            .writes(Usage::Compute, &[image(t.shelter)]);
        if complete {
            declaring
                .compute("cloud_noise", Shader::CloudNoise, push, t.noise_groups())
                .writes(Usage::Compute, &[image(t.cloud_noise)]);
        }
        if data.backdrop != NO_BACKDROP {
            return;
        }
        let halved = data.view != 0 && !complete;
        let [across, down] = t.sky_groups(complete);
        let half = down / 2;
        let sky = PushData {
            step_size: if halved { (data.index & 1) * half * 8 } else { 0 },
            filter_shadow: u32::from(halved),
            ..push
        };
        declaring
            .compute(
                "sky",
                Shader::SkyMap,
                sky,
                [across, if halved { half } else { down }],
            )
            .reads(Usage::Compute, &[image(t.cloud_noise)])
            .writes(Usage::Compute, &[image(t.sky)]);
        declaring
            .graph
            .pass("sky_mips", Work::Mips(t.sky))
            .writes(Usage::Transfer, &[image(t.sky)]);
    }

    fn declare_surface(&self, declaring: &mut Declaring<'_>, data: &FrameData, frame: u64) {
        let (t, f, push) = (&self.targets, &self.targets.frame, plain(frame));
        let (now, before) = self.history();
        let size = data.size.map(|side| side.div_ceil(8));
        let old = images([t.depth[before], t.light_history[before]]);
        let mut gbuffer = declaring
            .tracing("gbuffer", Shader::Gbuffer, push, size)
            .reads(Usage::Compute, &old);
        if let Some(clusters) = self.clusters() {
            gbuffer = gbuffer.reads(
                Usage::Compute,
                &[Resource::Buffer(clusters.work), image(f.visibility)],
            );
        }
        gbuffer.writes(
            Usage::Compute,
            &images([t.depth[now], t.normals[now], f.albedo, f.material, f.motion]),
        );
        declaring
            .tracing("windows", Shader::Windows, push, size)
            .reads(Usage::Compute, &old)
            .reads(Usage::Compute, &[image(t.depth[now])])
            .writes(Usage::Compute, &images([t.normals[now], f.albedo, f.material]));
    }

    fn declare_light(&self, declaring: &mut Declaring<'_>, data: &FrameData, frame: u64) -> ImageId {
        let (t, f, push) = (&self.targets, &self.targets.frame, plain(frame));
        let (now, before) = self.history();
        let size = data.size.map(|side| side.div_ceil(8));
        let (depth, normals, history) = (t.depth[now], t.normals[now], t.light_history[now]);
        let old = images([
            t.depth[before],
            t.normals[before],
            t.light_history[before],
            t.moments[before],
        ]);
        let exposure = Resource::Buffer(self.exposure);
        let held = self.second.as_ref().filter(|_| data.first_eye != 0);
        if let Some(first) = held.map(|second| second.held(now)) {
            let push = PushData {
                source: f.filter_a.slot(),
                ..push
            };
            declaring
                .compute("share", Shader::Share, push, size)
                .reads(
                    Usage::Compute,
                    &images([depth, normals, first[0], first[1], f.filter_a]),
                )
                .writes(Usage::Compute, &images([f.light, t.moments[now]]));
        }
        let marks = [image(t.moments[now])];
        let marks = if data.first_eye != 0 { &marks[..] } else { &[] };
        let lighting = declaring
            .tracing("lighting", Shader::Lighting, push, size)
            .reads(Usage::Compute, marks)
            .reads(Usage::Compute, &images([depth, normals, f.material, f.motion]))
            .reads(Usage::Compute, &old)
            .reads(Usage::Compute, &[exposure])
            .writes(Usage::Compute, &[image(f.light)]);
        if let Some(reservoirs) = &self.reservoirs {
            lighting
                .reads(Usage::Compute, &[Resource::Buffer(reservoirs.buffers[before])])
                .writes(Usage::Compute, &[Resource::Buffer(reservoirs.buffers[now])]);
        }
        if data.fovea > 0.0 {
            let push = PushData { step_size: 2, ..push };
            let blocks = data.size.map(|side| side.div_ceil(16));
            declaring
                .tracing("lighting", Shader::Lighting, push, blocks)
                .reads(Usage::Compute, marks)
                .reads(Usage::Compute, &images([depth, normals, f.material, f.motion]))
                .reads(Usage::Compute, &old)
                .reads(Usage::Compute, &[exposure])
                .writes(Usage::Compute, &[image(f.light)]);
        }
        declaring
            .tracing("fog", Shader::Fog, push, FOG_SIZE.map(|side| side / 8))
            .reads(Usage::Compute, &old)
            .reads(Usage::Compute, &[image(t.fog[before])])
            .writes(Usage::Compute, &[image(t.fog[now])]);
        declaring
            .compute("fog_sum", Shader::FogSum, push, [16, 9])
            .reads(Usage::Compute, &[image(t.fog[now])])
            .writes(Usage::Compute, &[image(t.fog_sum)]);
        declaring
            .compute("temporal", Shader::Temporal, push, size)
            .reads(Usage::Compute, &images([depth, normals, f.motion, f.light]))
            .reads(Usage::Compute, marks)
            .reads(Usage::Compute, &old)
            .writes(Usage::Compute, &images([f.filter_a, t.moments[now]]));
        let chain = [
            (f.filter_a, history, 1, 0),
            (history, f.filter_b, 2, 1),
            (f.filter_b, f.filter_a, 4, 1),
            (f.filter_a, f.filter_b, 8, 0),
            (f.filter_b, f.filter_a, 16, 0),
        ];
        let steps = if self.reconstructing() { 1 } else { chain.len() };
        for (source, target, step_size, filter_shadow) in chain.into_iter().take(steps) {
            let push = PushData {
                frame,
                source: source.slot(),
                target: target.slot(),
                step_size,
                filter_shadow,
            };
            declaring
                .compute("filter", Shader::Filter, push, size)
                .reads(Usage::Compute, &images([depth, normals, t.moments[now], source]))
                .writes(Usage::Compute, &[image(target)]);
        }
        if self.reconstructing() {
            f.light
        } else {
            f.filter_a
        }
    }

    fn declare_output(&self, declaring: &mut Declaring<'_>, data: &FrameData, frame: u64, light: ImageId) {
        let (t, f, push) = (&self.targets, &self.targets.frame, plain(frame));
        let (now, before) = self.history();
        let size = data.size.map(|side| side.div_ceil(8));
        let (depth, normals, resolved) = (t.depth[now], t.normals[now], t.resolved[now]);
        let exposure = Resource::Buffer(self.exposure);
        let lit = PushData {
            source: light.slot(),
            ..push
        };
        let kept = self
            .scene
            .as_ref()
            .and_then(|scene| scene.kept_light)
            .map(Resource::Buffer);
        let compose = declaring
            .tracing("compose", Shader::Compose, lit, size)
            .reads(
                Usage::Compute,
                &images([
                    depth,
                    normals,
                    f.albedo,
                    f.material,
                    light,
                    t.fog_sum,
                    t.depth[before],
                    t.light_history[before],
                ]),
            )
            .writes(Usage::Compute, &[image(f.hdr)])
            .writes(Usage::Compute, kept.as_slice());
        if self.reconstructing() {
            compose.writes(Usage::Compute, &images(f.guides));
        }
        if self.scene.as_ref().is_some_and(|scene| scene.textures.glassy()) {
            declaring
                .tracing("glass", Shader::Glass, push, size)
                .reads(
                    Usage::Compute,
                    &images([
                        depth,
                        f.material,
                        t.fog_sum,
                        t.depth[before],
                        t.light_history[before],
                    ]),
                )
                .reads(Usage::Compute, &[exposure])
                .writes(Usage::Compute, &[image(f.hdr)])
                .writes(Usage::Compute, kept.as_slice());
        }
        self.declare_particles(declaring, data, push);
        self.declare_upscaling(declaring, data, push);
        self.declare_paths(declaring, push, resolved);
        declaring
            .graph
            .pass("bloom_mips", Work::Mips(resolved))
            .writes(Usage::Transfer, &[image(resolved)]);
        let metering = declaring
            .compute("exposure", Shader::Exposure, push, [1, 1])
            .reads(Usage::Compute, &images([resolved, depth]))
            .writes(Usage::Compute, &[exposure]);
        if let Some(second) = self.second.as_ref().filter(|_| data.shared_exposure != 0) {
            metering.reads(Usage::Compute, &[Resource::Buffer(second.exposure)]);
        }
        let picture = self.declare_lens(declaring, data, push, [depth, resolved]);
        let output = self.output.map(|side| side.div_ceil(8));
        let post = declaring
            .compute("post", Shader::Post, lit, output)
            .reads(
                Usage::Compute,
                &images([resolved, picture, depth, normals, t.shelter, t.sky]),
            )
            .reads(Usage::Compute, &[exposure])
            .writes(Usage::Compute, &[image(self.screen())]);
        if data.debug != 0 {
            post.reads(Usage::Compute, &images([light, f.light]));
        }
        let eye = data.pane as usize;
        if !self.boards.is_empty(eye) {
            let screen = [image(self.screen())];
            declaring
                .graph
                .pass("boards", Work::Boards { push, eye })
                .reads(Usage::Compute, &[image(depth)])
                .writes(Usage::Compute, &screen);
        }
        self.declare_lines(declaring, push);
        if self.neural_size.is_some() {
            self.declare_neural(declaring, data, push);
        }
    }

    fn declare_upscaling(&self, declaring: &mut Declaring<'_>, data: &FrameData, push: PushData) {
        let (t, f) = (&self.targets, &self.targets.frame);
        let (now, before) = self.history();
        let resolved = image(t.resolved[now]);
        if self.dlss_size.is_none() {
            let output = self.output.map(|side| side.div_ceil(8));
            let old = images([t.depth[before], t.resolved[before]]);
            declaring
                .compute("upscale", Shader::Upscale, push, output)
                .reads(Usage::Compute, &images([f.hdr, t.depth[now], f.motion]))
                .reads(Usage::Compute, &old)
                .reads(Usage::Compute, &[Resource::Buffer(self.exposure)])
                .writes(Usage::Compute, &[resolved]);
            return;
        }
        let push = PushData {
            target: f.upscaler_depth.slot(),
            ..push
        };
        let size = data.size.map(|side| side.div_ceil(8));
        declaring
            .compute("dlss_inputs", Shader::DlssInputs, push, size)
            .reads(Usage::Compute, &[image(t.depth[now])])
            .writes(Usage::Compute, &[image(f.upscaler_depth)]);
        let dlss = declaring
            .graph
            .pass("dlss", Work::Dlss)
            .reads(Usage::Compute, &images([f.hdr, f.upscaler_depth, f.motion]))
            .writes(Usage::Compute, &[resolved])
            .writes(Usage::Transfer, &[resolved]);
        if self.reconstructing() {
            dlss.reads(Usage::Compute, &images(f.guides));
        }
    }

    fn declare_neural(&self, declaring: &mut Declaring<'_>, data: &FrameData, push: PushData) {
        let screen = image(self.screen());
        let [color, motion, output] = images(self.targets.frame.neural);
        let groups = |size: [u32; 2]| size.map(|side| side.div_ceil(8));
        declaring
            .compute(
                "neural_inputs",
                Shader::NeuralInputs,
                push,
                groups(data.neural_size),
            )
            .reads(Usage::Compute, &[screen, image(self.targets.frame.motion)])
            .writes(Usage::Compute, &[color, motion]);
        declaring
            .graph
            .pass("neural", Work::Neural)
            .reads(Usage::Compute, &[color, motion])
            .writes(Usage::Compute, &[output])
            .writes(Usage::Transfer, &[output]);
        declaring
            .compute("neural_resolve", Shader::NeuralResolve, push, groups(self.output))
            .reads(Usage::Compute, &[color, output])
            .writes(Usage::Compute, &[screen]);
    }

    pub(super) fn history(&self) -> (usize, usize) {
        ((self.index & 1) as usize, (self.index & 1 ^ 1) as usize)
    }
}

fn declare_sea(declaring: &mut Declaring<'_>, sea: &Sea, push: PushData) {
    let (work, waves) = (images(sea.work), images(sea.waves));
    for step_size in [0, 1] {
        let push = PushData { step_size, ..push };
        declaring
            .compute("sea", Shader::SeaTransform, push, [256, 3])
            .writes(Usage::Compute, &work);
    }
    declaring
        .compute("sea", Shader::SeaWaves, push, [32, 96])
        .reads(Usage::Compute, &work)
        .writes(Usage::Compute, &waves);
    declaring
        .graph
        .pass("sea_mips", Work::SeaMips)
        .writes(Usage::Transfer, &waves);
}
