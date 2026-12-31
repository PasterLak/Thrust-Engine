use super::Renderer;
use super::passes::{Declaring, image, images};
use super::record::Work;
use super::shaders::Shader;
use crate::frame::{FrameData, PushData};
use thrust_gpu::{Resource, UpscalerVendor, Usage};

impl Renderer {
    pub(super) fn declare_upscaling(&self, declaring: &mut Declaring<'_>, data: &FrameData, push: PushData) {
        let (t, f) = (&self.targets, &self.targets.frame);
        let (now, before) = self.history();
        let resolved = image(t.resolved[now]);
        if self.dlss_size.is_none() {
            if data.size == self.output && !self.headset {
                let old = images([t.depth[before], t.resolved[before]]);
                declaring
                    .compute(
                        "upscale",
                        Shader::Smooth,
                        push,
                        self.output.map(|side| side.div_ceil(16)),
                    )
                    .reads(Usage::Compute, &images([f.hdr, t.depth[now], f.motion]))
                    .reads(Usage::Compute, &old)
                    .reads(Usage::Compute, &[Resource::Buffer(self.exposure)])
                    .writes(Usage::Compute, &[resolved]);
                return;
            }
            let output = self.output.map(|side| side.div_ceil(8));
            let around = PushData {
                source: f.filter_b.slot(),
                target: f.filter_b.slot(),
                ..push
            };
            let size = data.size.map(|side| side.div_ceil(8));
            declaring
                .compute("dilate", Shader::Dilate, around, size)
                .reads(Usage::Compute, &images([t.depth[now], t.depth[before], f.motion]))
                .writes(Usage::Compute, &[image(f.filter_b)]);
            declaring
                .compute("upscale", Shader::Upscale, around, output)
                .reads(Usage::Compute, &images([f.hdr, f.filter_b, t.resolved[before]]))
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
        let (name, work) = match self.settings.upscaler.vendor() {
            Some(UpscalerVendor::Fsr) => ("fsr", Work::Enlarge),
            Some(UpscalerVendor::Xess) => ("xess", Work::Enlarge),
            _ => {
                let work = Work::Dlss {
                    eye: data.view.saturating_sub(1) as usize,
                    output: t.resolved[now],
                    reset: data.reset != 0,
                };
                ("dlss", work)
            }
        };
        let vendor = declaring
            .graph
            .pass(name, work)
            .reads(Usage::Compute, &images([f.hdr, f.upscaler_depth, f.motion]))
            .writes(Usage::Compute, &[resolved])
            .writes(Usage::Transfer, &[resolved]);
        if self.reconstructing() {
            vendor.reads(Usage::Compute, &images(f.guides));
        }
    }

    pub(super) fn declare_neural(&self, declaring: &mut Declaring<'_>, data: &FrameData, push: PushData) {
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
