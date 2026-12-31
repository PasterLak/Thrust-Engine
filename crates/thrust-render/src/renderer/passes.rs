use super::Renderer;
use super::eyes::SecondEye;
use super::panes::MAX_PANES;
use super::record::Work;
use super::shaders::Shader;
use crate::MOST_SMOKE_BOXES;
use crate::backdrops::NO_BACKDROP;
use crate::frame::{FrameData, PushData};
use crate::ruts::Ruts;
use crate::targets::{FOG_SIZE, Sea};
use crate::tracks::Tracks;
use thrust_core::bytemuck::Zeroable;
use thrust_gpu::{Groups, ImageId, Resource, Usage};
use thrust_graph::{Graph, PassBuilder};

const SHARED_STEPS: usize = 3;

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
    pub world: [Resource; 12 + MAX_PANES + MOST_SMOKE_BOXES],
}

impl Declaring<'_> {
    pub fn compute(
        &mut self,
        name: &'static str,
        shader: Shader,
        push: PushData,
        groups: impl Into<Groups>,
    ) -> PassBuilder<'_, Work> {
        let groups = groups.into();
        self.graph.pass(name, Work::Dispatch { shader, push, groups })
    }

    pub fn tracing(
        &mut self,
        name: &'static str,
        shader: Shader,
        push: PushData,
        groups: impl Into<Groups>,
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
        self.declare_ruts(&mut graph, frame);
        self.declare_scene(&mut graph, data, frame);
        self.declare_roof_map(&mut graph, data, frame);
        self.declare_room_shadows(&mut graph, data, frame);
        self.declare_raster(&mut graph, frame);
        self.declare_sun_pages(&mut graph, data, frame);
        let targets = &self.targets;
        let waves = targets.sea.map_or([targets.shelter; 3], |sea| sea.waves);
        let ripples = self
            .ripples
            .as_ref()
            .map_or(targets.shelter, |ripples| ripples.images()[0]);
        let [animated, previous] = self.scene.as_ref().map_or([Resource::Scene; 2], |scene| {
            [scene.animated, scene.previous].map(Resource::Buffer)
        });
        let screens = std::array::from_fn::<_, MAX_PANES, _>(|index| {
            image(self.panes.get(index).map_or(targets.sky, SecondEye::screen))
        });
        let smoke = [0, 1, 2, 3].map(|index| image(self.smoke_picture(index)));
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
                image(ripples),
                screens[0],
                screens[1],
                screens[2],
                screens[3],
                image(self.ruts.as_ref().map_or(targets.shelter, Ruts::picture)),
                smoke[0],
                smoke[1],
                smoke[2],
                smoke[3],
            ],
        };
        self.declare_smoke(&mut declaring, plain(frame));
        self.declare_surroundings(&mut declaring, data, frame);
        for (index, (data, frame)) in frames.iter().zip(addresses).enumerate() {
            self.for_eye(index, |renderer| {
                let light = if renderer.lights_directly() && renderer.rooms.is_some() {
                    renderer.declare_room_light(&mut declaring, data, *frame);
                    renderer.targets.frame.light
                } else if renderer.lights_directly() {
                    renderer.declare_direct(&mut declaring, data, *frame);
                    renderer.targets.frame.light
                } else {
                    renderer.declare_surface(&mut declaring, data, *frame);
                    let light = renderer.declare_light(&mut declaring, data, *frame);
                    renderer.declare_compose(&mut declaring, data, *frame, light);
                    light
                };
                renderer.declare_output(&mut declaring, data, *frame, light);
            });
        }
        self.declare_panes(&mut declaring, frames, addresses);
        self.declare_generation(&mut declaring, data, frame);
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
        let traces = self.casts_rays();
        let pending = scene.tracks.as_ref().and_then(Tracks::pending);
        if let Some(pending) = pending.filter(|_| traces) {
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
        self.declare_gathering(graph, data, push);
        graph
            .pass("animate", run(Shader::Animate, push, groups))
            .reads(
                Usage::Compute,
                &[Resource::Buffer(scene.particles.pool), Resource::Vertices],
            )
            .writes(Usage::Compute, &written);
        if !scene.stirred.is_empty() || !scene.reshaped.is_empty() {
            graph
                .pass("deform", Work::Deform { push })
                .writes(Usage::Compute, &[Resource::Vertices]);
            if traces {
                graph
                    .pass("refit", Work::Refit)
                    .reads(Usage::Build, &[Resource::Vertices])
                    .writes(Usage::Build, &[Resource::Shapes]);
            }
        }
        if !scene.actors.jobs.is_empty() {
            graph
                .pass("skin", Work::Skin { push })
                .writes(Usage::Compute, &[Resource::Vertices]);
        }
        if !traces {
            return;
        }
        if scene.soil.as_ref().is_some_and(|soil| soil.jobs() > 0) {
            graph
                .pass("soil", Work::Soil { push })
                .writes(Usage::Compute, &[Resource::Vertices]);
            graph
                .pass("soil_shapes", Work::SoilShapes)
                .reads(Usage::Build, &[Resource::Vertices])
                .writes(Usage::Build, &[Resource::Shapes]);
        }
        if !scene.actors.jobs.is_empty() {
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
        if self.rooms.is_some() {
            return;
        }
        let (t, push, complete) = (&self.targets, plain(frame), data.reset != 0);
        if let Some(sea) = t.sea.as_ref().filter(|_| self.sea_pace.due) {
            let push = PushData {
                source: self.sea_pace.elapsed.to_bits(),
                ..push
            };
            declare_sea(declaring, sea, push);
        }
        if t.sea.is_some() {
            self.declare_ripples(declaring, push);
        }
        if !self.casts_rays() || self.roof_map().is_some() {
            self.declare_roofs(declaring, data, frame);
        } else {
            declaring
                .compute("shelter", Shader::Shelter, push, t.shelter_groups(complete))
                .reads(
                    Usage::Compute,
                    &[Resource::Scene, Resource::Shapes, Resource::Vertices],
                )
                .writes(Usage::Compute, &[image(t.shelter)]);
        }
        if complete {
            declaring
                .compute("cloud_noise", Shader::CloudNoise, push, t.noise_groups())
                .writes(Usage::Compute, &[image(t.cloud_noise)]);
        }
        if data.backdrop != NO_BACKDROP || self.own_air.is_some() {
            return;
        }
        declaring
            .compute(
                "sky",
                Shader::SkyMap,
                push,
                t.sky_groups(complete, self.sky_pace.rows),
            )
            .reads(Usage::Compute, &[image(t.cloud_noise)])
            .writes(Usage::Compute, &[image(t.sky)]);
        if !self.sky_pace.finished {
            return;
        }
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
            .tracing("gbuffer", self.placed(Shader::Gbuffer), push, size)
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
        if !self.scene.as_ref().is_some_and(|scene| scene.windowed) {
            return;
        }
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
        let shares = self.shares_bounce();
        let bounces = self.settings.global_illumination > 0;
        if shares && bounces {
            let cells = data.size.map(|side| side.div_ceil(2).div_ceil(8));
            declaring
                .tracing("gather", Shader::Gather, push, cells)
                .reads(Usage::Compute, &images([depth, normals]))
                .reads(Usage::Compute, &old)
                .reads(Usage::Compute, &[exposure])
                .writes(Usage::Compute, &[image(f.filter_b)]);
            let widths = [(f.filter_b, f.filter_a, 4, 1), (f.filter_a, f.filter_b, 8, 0)];
            for (source, target, step_size, slanted) in widths {
                let push = PushData {
                    frame,
                    source: source.slot(),
                    target: target.slot(),
                    step_size,
                    filter_shadow: slanted,
                };
                declaring
                    .compute("gather_filter", Shader::GatherFilter, push, cells)
                    .reads(Usage::Compute, &images([depth, normals, source]))
                    .writes(Usage::Compute, &[image(target)]);
            }
        }
        let lighting = match (shares, bounces) {
            (true, true) => Shader::LightingShared,
            (true, false) => Shader::LightingPlain,
            (false, _) => self.placed(Shader::Lighting),
        };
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
        let mut lighting = declaring
            .tracing("lighting", lighting, push, size)
            .reads(Usage::Compute, marks)
            .reads(Usage::Compute, &images([depth, normals, f.material, f.motion]))
            .reads(Usage::Compute, &old)
            .reads(Usage::Compute, &[exposure])
            .writes(Usage::Compute, self.kept_light().as_slice())
            .writes(Usage::Compute, &[image(f.light)]);
        if shares && bounces {
            lighting = lighting.reads(Usage::Compute, &[image(f.filter_b)]);
        }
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
                .writes(Usage::Compute, self.kept_light().as_slice())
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
        let steps = if self.reconstructing() {
            1
        } else if self.shares_bounce() {
            SHARED_STEPS
        } else {
            chain.len()
        };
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
            if steps == 4 { f.filter_b } else { f.filter_a }
        }
    }

    fn declare_compose(&self, declaring: &mut Declaring<'_>, data: &FrameData, frame: u64, light: ImageId) {
        let (t, f) = (&self.targets, &self.targets.frame);
        let (now, before) = self.history();
        let size = data.size.map(|side| side.div_ceil(8));
        let (depth, normals) = (t.depth[now], t.normals[now]);
        let lit = PushData {
            source: light.slot(),
            ..plain(frame)
        };
        let kept = self.kept_light();
        let compose = declaring
            .tracing("compose", self.placed(Shader::Compose), lit, size)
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
                .tracing("glass", Shader::Glass, plain(frame), size)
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
                .reads(Usage::Compute, &[Resource::Buffer(self.exposure)])
                .writes(Usage::Compute, &[image(f.hdr)])
                .writes(Usage::Compute, kept.as_slice());
        }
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
