use super::passes::{Declaring, image, images, plain};
use super::record::Work;
use super::shaders::Shader;
use super::{FrameStats, Renderer};
use crate::frame::{FrameData, PushData};
use thrust_gpu::{ImageId, Resource, Usage};
use thrust_graph::Graph;

impl Renderer {
    pub fn output(&self) -> [u32; 2] {
        self.output
    }

    pub fn textures_settled(&self) -> bool {
        self.scene.as_ref().is_some_and(|scene| scene.textures.settled())
    }

    pub fn screen(&self) -> ImageId {
        self.targets
            .wide_screen
            .filter(|_| self.settings.paper_white.is_some())
            .unwrap_or(self.targets.screen)
    }

    pub fn stats(&self) -> FrameStats<'_> {
        FrameStats {
            passes: &self.timings,
            gpu_milliseconds: self.gpu_milliseconds,
            wait_milliseconds: self.wait_milliseconds,
            internal: self.internal,
            texture_bytes: self
                .scene
                .as_ref()
                .map_or(0, |scene| scene.textures.resident_bytes()),
        }
    }

    pub fn describe_graph(&self) -> String {
        self.graph.describe()
    }

    pub(super) fn declare_output(
        &self,
        declaring: &mut Declaring<'_>,
        data: &FrameData,
        frame: u64,
        light: ImageId,
    ) {
        let (t, f, push) = (&self.targets, &self.targets.frame, plain(frame));
        let now = self.history().0;
        let (depth, normals, resolved) = (t.depth[now], t.normals[now], t.resolved[now]);
        let exposure = Resource::Buffer(self.exposure);
        self.declare_particles(declaring, data, push);
        self.declare_sprites(declaring, frame);
        self.declare_upscaling(declaring, data, push);
        self.declare_paths(declaring, push, resolved);
        declaring
            .graph
            .pass("bloom_mips", Work::Mips(resolved))
            .writes(Usage::Transfer, &[image(resolved)]);
        declaring
            .compute(
                "bloom",
                Shader::Bloom,
                push,
                self.output.map(|side| side.div_ceil(32)),
            )
            .reads(Usage::Compute, &[image(resolved)])
            .writes(Usage::Compute, &[image(f.bloom)]);
        let metering = declaring
            .compute("exposure", Shader::Exposure, push, [1, 1])
            .reads(Usage::Compute, &images([resolved, depth]))
            .writes(Usage::Compute, &[exposure]);
        if let Some(second) = self.second.as_ref().filter(|_| data.shared_exposure != 0) {
            metering.reads(Usage::Compute, &[Resource::Buffer(second.exposure)]);
        }
        let seen = self.declare_lens(declaring, data, push, [depth, resolved]);
        let [picture, painted] = self.declare_light_effects(declaring, data, frame, seen);
        let lit = PushData {
            source: light.slot(),
            target: painted.slot(),
            ..push
        };
        let output = self.output.map(|side| side.div_ceil(8));
        let post = declaring
            .compute("post", Shader::Post, lit, output)
            .reads(
                Usage::Compute,
                &images([resolved, picture, depth, normals, t.shelter, t.sky, f.bloom]),
            )
            .reads(Usage::Compute, &[exposure])
            .writes(Usage::Compute, &[image(painted)]);
        if data.debug != 0 {
            post.reads(Usage::Compute, &images([light, f.light]));
        }
        self.declare_picture_effects(declaring, data, frame, painted);
        let eye = data.pane as usize;
        if !self.boards.is_empty(eye) {
            let screen = [image(self.screen())];
            declaring
                .graph
                .pass("boards", Work::Boards { push, eye })
                .reads(Usage::Compute, &[image(depth)])
                .writes(Usage::Compute, &screen);
        }
        self.declare_lines(declaring, push, data.bend.x > 0.0);
        if self.neural_size.is_some() {
            self.declare_neural(declaring, data, push);
        }
    }

    pub(super) fn declare_ruts(&self, graph: &mut Graph<Work>, frame: u64) {
        let Some(ruts) = &self.ruts else { return };
        let picture = [image(ruts.picture())];
        for (name, press) in ruts.pending(frame).into_iter().flatten() {
            graph
                .pass(name, Work::Ruts(press))
                .writes(Usage::Target, &picture);
        }
    }

    pub(super) fn declare_sprites(&self, declaring: &mut Declaring<'_>, frame: u64) {
        let Some(sprites) = &self.sprites else { return };
        let (t, f) = (&self.targets, &self.targets.frame);
        let (now, _) = self.history();
        let read = images([
            t.depth[now],
            t.normals[now],
            f.albedo,
            f.material,
            t.fog_sum,
            t.sky,
        ]);
        for (name, layer) in sprites.layers(frame).into_iter().flatten() {
            declaring
                .graph
                .pass(name, Work::Sprites(layer))
                .reads(Usage::Shade, &read)
                .reads(Usage::Shade, &[Resource::Buffer(self.exposure)])
                .writes(Usage::Target, &[image(f.hdr)]);
        }
    }
}
