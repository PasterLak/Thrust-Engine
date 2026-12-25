use super::Renderer;
use super::passes::{Declaring, image, plain};
use super::record::Work;
use super::shaders::Shader;
use crate::frame::{FrameData, PushData};
use crate::room_shadows::RoomShadows;
use thrust_core::Result;
use thrust_gpu::{Commands, Groups, MeshDraw, Resource, Tile, Tiles, Usage};
use thrust_graph::Graph;

impl Renderer {
    pub(super) fn room_shadows(&self) -> Option<&RoomShadows> {
        let rooms = self.rooms.as_ref()?;
        let wanted = self.settings.maps_shadows() && self.lights_directly();
        wanted.then_some(&rooms.shadows)
    }

    pub(super) fn declare_room_shadows(&self, graph: &mut Graph<Work>, data: &FrameData, frame: u64) {
        let (Some(shadows), Some(scene)) = (self.room_shadows(), &self.scene) else {
            return;
        };
        let (Some((buffer, atlas)), Some(clusters)) = (shadows.buffers, self.clusters()) else {
            return;
        };
        let work = [Resource::Buffer(buffer)];
        graph
            .pass("clear", Work::ClearRoomShadows)
            .writes(Usage::Transfer, &work);
        let tiles = shadows.tiles().len() as u32;
        if tiles == 0 {
            return;
        }
        let seen = [Resource::Buffer(scene.animated), Resource::Buffer(clusters.work)];
        let stages = [
            Groups::Count([data.instance_count.div_ceil(64), tiles]),
            Groups::Indirect(buffer, 0),
        ];
        for (source, groups) in (0..).zip(stages) {
            let casters = Work::Dispatch {
                shader: Shader::LampCasters,
                push: PushData {
                    source,
                    ..plain(frame)
                },
                groups,
            };
            graph
                .pass("lamp_casters", casters)
                .reads(Usage::Indirect, &work)
                .reads(Usage::Compute, &seen)
                .writes(Usage::Compute, &work);
        }
        graph
            .pass("lamp_shadows", Work::RoomShadows(frame))
            .reads(Usage::Indirect, &work)
            .reads(Usage::Shade, &work)
            .reads(Usage::Shade, &seen)
            .writes(Usage::Target, &[image(atlas)]);
    }

    pub(super) fn draw_room_shadows(
        &self,
        commands: &mut Commands<'_>,
        name: &'static str,
        frame: u64,
    ) -> Result<()> {
        let (Some(shadows), Some(pipelines)) = (self.room_shadows(), self.pipelines.lamps) else {
            return Ok(());
        };
        let Some((work, atlas)) = shadows.buffers else {
            return Ok(());
        };
        let tiles = (0..).zip(shadows.tiles()).map(|(source, (area, offsets))| Tile {
            area,
            push: PushData {
                source,
                ..plain(frame)
            },
            draws: std::array::from_fn(|list| MeshDraw {
                pipeline: pipelines[list],
                arguments_offset: offsets[list],
            }),
        });
        let pass = Tiles {
            name,
            depth: atlas,
            size: crate::lamp_maps::ATLAS,
            arguments: work,
        };
        commands.raster_tiles(&pass, tiles)
    }

    pub(super) fn declare_room_light(&self, declaring: &mut Declaring<'_>, data: &FrameData, frame: u64) {
        let (t, f) = (&self.targets, &self.targets.frame);
        let now = self.history().0;
        let size = data.size.map(|side| side.div_ceil(8));
        let mut shade = declaring
            .tracing("shade", Shader::InteriorShade, plain(frame), size)
            .reads(Usage::Compute, &[Resource::Buffer(self.exposure)])
            .writes(Usage::Compute, &[t.depth[now], f.motion, f.hdr].map(image));
        if let Some(clusters) = self.clusters() {
            let drawn = [
                Resource::Buffer(clusters.work),
                image(f.visibility),
                image(f.drawn_depth),
            ];
            shade = shade.reads(Usage::Compute, &drawn);
        }
        if let Some((work, atlas)) = self.room_shadows().and_then(|shadows| shadows.buffers) {
            shade.reads(Usage::Compute, &[Resource::Buffer(work), image(atlas)]);
        }
    }
}
