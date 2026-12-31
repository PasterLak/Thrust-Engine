use super::Renderer;
use super::passes::{image, plain};
use super::record::Work;
use super::shaders::Shader;
use crate::frame::{FrameData, PushData};
use crate::roofs::{self, Roofs};
use crate::sun_pages::{ATLAS, PageStep, SunPages};
use thrust_core::Result;
use thrust_core::bytemuck::bytes_of;
use thrust_gpu::{Commands, Groups, MeshDraw, Raster, Resource, Usage};
use thrust_graph::Graph;

const MARK_PIXELS: u32 = 32;

impl Renderer {
    fn casting(&self) -> Option<[Resource; 3]> {
        let (scene, clusters) = (self.scene.as_ref()?, self.clusters()?);
        Some([
            Resource::Buffer(scene.animated),
            Resource::Buffer(clusters.work),
            Resource::Vertices,
        ])
    }

    fn declare_casters(
        graph: &mut Graph<Work>,
        shader: Shader,
        (work, seen): (Resource, [Resource; 3]),
        (instances, frame): (u32, u64),
    ) {
        let buffer = match work {
            Resource::Buffer(buffer) => buffer,
            _ => return,
        };
        let stages = [
            Groups::Count([instances.div_ceil(64), 1]),
            Groups::Indirect(buffer, 0),
        ];
        for (source, groups) in (0..).zip(stages) {
            let push = PushData {
                source,
                ..plain(frame)
            };
            graph
                .pass("casters", Work::Dispatch { shader, push, groups })
                .reads(Usage::Indirect, &[work])
                .reads(Usage::Compute, &seen)
                .writes(Usage::Compute, &[work]);
        }
    }

    pub(super) fn declare_roof_map(&self, graph: &mut Graph<Work>, data: &FrameData, frame: u64) {
        let (Some(roofs), Some(seen)) = (self.roof_map(), self.casting()) else {
            return;
        };
        if !roofs.due {
            return;
        }
        let work = Resource::Buffer(roofs.work);
        graph
            .pass("clear", Work::ClearRoofs)
            .writes(Usage::Transfer, &[work]);
        let count = (data.instance_count, frame);
        Self::declare_casters(graph, Shader::Casters, (work, seen), count);
        graph
            .pass("roofs", Work::Roofs(frame))
            .reads(Usage::Indirect, &[work])
            .reads(Usage::Shade, &[work])
            .reads(Usage::Shade, &seen)
            .writes(Usage::Target, &[image(roofs.map)]);
    }

    pub(super) fn declare_sun_pages(&self, graph: &mut Graph<Work>, data: &FrameData, frame: u64) {
        let (Some(sun), Some(seen)) = (self.sun_pages(), self.casting()) else {
            return;
        };
        let work = Resource::Buffer(sun.work);
        let before = self.history().1;
        let depths = [self.targets.frame.drawn_depth, self.targets.depth[before]].map(image);
        graph
            .pass("clear", Work::ClearSun)
            .writes(Usage::Transfer, &[work]);
        let mark = Work::Dispatch {
            shader: Shader::SunMark,
            push: plain(frame),
            groups: Groups::Count(data.size.map(|side| side.div_ceil(MARK_PIXELS))),
        };
        graph
            .pass("sun_mark", mark)
            .reads(Usage::Compute, &depths)
            .writes(Usage::Compute, &[work]);
        for step in PageStep::ALL {
            let pages = Work::Dispatch {
                shader: Shader::SunPages,
                push: PushData {
                    source: step as u32,
                    ..plain(frame)
                },
                groups: Groups::Count([step.groups(data.instance_count), 1]),
            };
            graph
                .pass("sun_pages", pages)
                .reads(Usage::Compute, &seen)
                .writes(Usage::Compute, &[work, Resource::Buffer(sun.poses)]);
        }
        let count = (data.instance_count, frame);
        Self::declare_casters(graph, Shader::SunCasters, (work, seen), count);
        graph
            .pass("sun_shadows", Work::SunPages(frame))
            .reads(Usage::Indirect, &[work])
            .reads(Usage::Shade, &[work])
            .reads(Usage::Shade, &seen)
            .writes(Usage::Target, &[image(sun.atlas)]);
    }

    pub(super) fn draw_roofs(
        &self,
        commands: &mut Commands<'_>,
        name: &'static str,
        frame: u64,
    ) -> Result<()> {
        let (Some(roofs), Some(pipelines)) = (self.roof_map(), self.pipelines.roofs) else {
            return Ok(());
        };
        let offsets = Roofs::draws();
        let draws: [_; 2] = std::array::from_fn(|list| MeshDraw {
            pipeline: pipelines[list],
            arguments_offset: offsets[list],
        });
        commands.raster(&Raster {
            name,
            color: None,
            depth: roofs.map,
            size: [roofs::SIZE; 2],
            clear: true,
            push: bytes_of(&plain(frame)),
            arguments: roofs.work,
            draws: &draws,
        })
    }

    pub(super) fn draw_sun_pages(
        &self,
        commands: &mut Commands<'_>,
        name: &'static str,
        frame: u64,
    ) -> Result<()> {
        let pipelines = self.pipelines.sun_clear.zip(self.pipelines.sun);
        let (Some(sun), Some((clear, [whole, cutout]))) = (self.sun_pages(), pipelines) else {
            return Ok(());
        };
        let offsets = SunPages::draws();
        let pipelines = [clear, whole, cutout];
        let draws: [_; 3] = std::array::from_fn(|list| MeshDraw {
            pipeline: pipelines[list],
            arguments_offset: offsets[list],
        });
        commands.raster(&Raster {
            name,
            color: None,
            depth: sun.atlas,
            size: ATLAS,
            clear: false,
            push: bytes_of(&plain(frame)),
            arguments: sun.work,
            draws: &draws,
        })
    }
}
