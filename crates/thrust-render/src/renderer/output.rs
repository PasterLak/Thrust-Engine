use super::passes::{Declaring, image, images, plain};
use super::record::Work;
use super::shaders::Shader;
use super::{FrameStats, Renderer};
use crate::frame::{FrameData, PushData};
use crate::targets::bloom_size;
use thrust_gpu::{ImageId, Resource, Usage};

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
        let lit = PushData {
            source: light.slot(),
            target: f.bloom.slot(),
            ..push
        };
        self.declare_sprites(declaring, frame);
        self.declare_upscaling(declaring, data, push);
        self.declare_paths(declaring, push, resolved);
        declaring
            .graph
            .pass("bloom_mips", Work::Mips(resolved))
            .writes(Usage::Transfer, &[image(resolved)]);
        declaring
            .compute("exposure", Shader::Exposure, push, [1, 1])
            .reads(Usage::Compute, &images([resolved, depth]))
            .writes(Usage::Compute, &[exposure]);
        let glow = PushData {
            target: f.bloom.slot(),
            ..push
        };
        declaring
            .compute(
                "bloom",
                Shader::Bloom,
                glow,
                bloom_size(self.output).map(|side| side.div_ceil(8)),
            )
            .reads(Usage::Compute, &[image(resolved)])
            .writes(Usage::Compute, &[image(f.bloom)]);
        let picture = self.declare_lens(declaring, data, push, [depth, resolved]);
        let output = self.output.map(|side| side.div_ceil(8));
        let post = declaring
            .compute("post", Shader::Post, lit, output)
            .reads(
                Usage::Compute,
                &images([resolved, picture, depth, normals, t.shelter, t.sky, f.bloom]),
            )
            .reads(Usage::Compute, &[exposure])
            .writes(Usage::Compute, &[image(self.screen())]);
        if data.debug != 0 {
            post.reads(Usage::Compute, &images([light, f.light]));
        }
        if self.neural_size.is_some() {
            self.declare_neural(declaring, data, push);
        }
    }

    fn declare_upscaling(&self, declaring: &mut Declaring<'_>, data: &FrameData, push: PushData) {
        let (t, f) = (&self.targets, &self.targets.frame);
        let (now, before) = self.history();
        let resolved = image(t.resolved[now]);
        if self.dlss_size.is_none() {
            let whole = data.size == self.output;
            let (shader, side) = if whole {
                (Shader::Smooth, 16)
            } else {
                (Shader::Upscale, 8)
            };
            let output = self.output.map(|length| length.div_ceil(side));
            let old = images([t.depth[before], t.resolved[before]]);
            declaring
                .compute("upscale", shader, push, output)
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
}
