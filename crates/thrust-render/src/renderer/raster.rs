use super::Renderer;
use super::passes::{image, plain};
use super::record::Work;
use super::shaders::Shader;
use crate::clusters::ClusterBuffers;
use crate::frame::PushData;
use thrust_gpu::{Groups, Resource, Usage};
use thrust_graph::Graph;

const FEWEST_PIXELS: u32 = 1_000_000;

impl Renderer {
    pub(super) fn shares_bounce(&self) -> bool {
        let single = !self.headset && !self.composed && !self.confined();
        self.settings.shared_bounce && self.reservoirs.is_none() && single
    }

    pub(super) fn clusters(&self) -> Option<&ClusterBuffers> {
        let [width, height] = self.internal_size();
        let worthwhile = self.settings.raster && width * height >= FEWEST_PIXELS;
        let useful = self.lights_directly() || worthwhile && self.rooms.is_none();
        if self.headset || self.composed || self.settings.panini > 0.0 || !useful {
            return None;
        }
        self.pipelines.clusters?;
        self.scene.as_ref()?.clusters.as_ref()
    }

    pub(super) fn declare_raster(&self, graph: &mut Graph<Work>, frame: u64) {
        let (Some(clusters), Some(scene)) = (self.clusters(), &self.scene) else {
            return;
        };
        let work = Resource::Buffer(clusters.work);
        let places = [Resource::Buffer(scene.animated), Resource::Buffer(scene.previous)];
        let images = [
            image(self.targets.frame.visibility),
            image(self.targets.frame.drawn_depth),
        ];
        for phase in [0, 1] {
            let push = PushData {
                source: phase,
                ..plain(frame)
            };
            let offset = u64::from(phase) * ClusterBuffers::SECOND_GROUPS;
            let cull = Work::Dispatch {
                shader: Shader::Cull,
                push,
                groups: Groups::Indirect(clusters.work, offset),
            };
            graph
                .pass("clusters", cull)
                .reads(Usage::Indirect, &[work])
                .reads(Usage::Compute, &places)
                .writes(Usage::Compute, &[work]);
            graph
                .pass("raster", Work::Draw { push })
                .reads(Usage::Indirect, &[work])
                .reads(Usage::Shade, &[work, places[0], Resource::Vertices])
                .writes(Usage::Target, &images);
            if phase == 0 {
                let pyramid = Work::Dispatch {
                    shader: Shader::Pyramid,
                    push,
                    groups: Groups::Count([16, 8]),
                };
                graph
                    .pass("pyramid", pyramid)
                    .reads(Usage::Compute, &images[1..])
                    .writes(Usage::Compute, &[work]);
            }
        }
    }
}
