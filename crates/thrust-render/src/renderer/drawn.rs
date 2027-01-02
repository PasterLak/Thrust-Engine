use super::Renderer;
use super::passes::{Declaring, image, images};
use super::pipelines::Flat;
use super::record::Work;
use super::shaders::Shader;
use crate::frame::{FrameData, PushData};
use crate::ripples::SIDE;
use crate::{Lines, Sheet};
use thrust_core::{Error, Result};
use thrust_gpu::{Format, Gpu, Groups, ImageDesc, ImageId, Resource, Usage};
use thrust_graph::Graph;

pub(super) const QUAD: u32 = 6;
const TRAIL: u32 = 42;
const LINE_PIECES: u32 = 16;

fn draw(push: PushData, vertices: u32) -> Work {
    Work::DrawParticles { push, vertices }
}

impl Renderer {
    pub fn lines(&mut self) -> &mut Lines {
        &mut self.lines
    }

    pub fn sheet(&mut self) -> &mut Sheet {
        &mut self.sheet
    }

    pub fn load_picture(&mut self, gpu: &mut Gpu, size: [u32; 2], pixels: &[u8]) -> Result<ImageId> {
        let (mips, data) = shrink(size, pixels)?;
        let desc = ImageDesc {
            width: size[0],
            height: size[1],
            mips,
            format: Format::Rgba8Unorm,
        };
        gpu.create_picture(desc, &data)
    }

    pub fn drop_picture(&mut self, gpu: &mut Gpu, picture: ImageId) {
        gpu.retire_image(picture);
    }

    pub(super) fn kept_light(&self) -> Option<Resource> {
        let scene = self.scene.as_ref()?;
        scene.kept_light.map(Resource::Buffer)
    }

    pub(super) fn declare_sheet(&self, declaring: &mut Declaring<'_>, frame: u64) {
        let Some((pipeline, address)) = self.pipelines.flat(Flat::Sheet).zip(self.sheet_records) else {
            return;
        };
        let count = self.sheet.count();
        let screens = [Some(self.screen()), self.generated_picture()];
        for screen in screens.into_iter().flatten() {
            let work = Work::DrawLines {
                push: PushData {
                    frame,
                    source: address as u32,
                    target: (address >> 32) as u32,
                    step_size: count as u32,
                    filter_shadow: self.output[0] | self.output[1] << 16,
                },
                pipeline,
                screen,
                vertices: count as u32 * QUAD,
            };
            let world = declaring.world;
            declaring
                .graph
                .pass("sheet", work)
                .reads(Usage::Shade, &world[10..])
                .writes(Usage::Target, &[image(screen)]);
        }
    }

    pub(super) fn declare_gathering(&self, graph: &mut Graph<Work>, data: &FrameData, push: PushData) {
        let Some(scene) = self.scene.as_ref().filter(|scene| scene.particles.gathers()) else {
            return;
        };
        let particles = &scene.particles;
        let run = |shader, groups: u32| Work::Dispatch {
            shader,
            push,
            groups: Groups::Count([groups, 1]),
        };
        graph
            .pass("particle_gather", run(Shader::ParticleGather, particles.groups()))
            .reads(Usage::Compute, &[Resource::Buffer(particles.pool)])
            .writes(Usage::Compute, &[Resource::Vertices]);
        if !particles.extras.glows.slots().is_empty() {
            graph
                .pass("particle_lamps", run(Shader::ParticleLamps, 1))
                .writes(Usage::Compute, &[Resource::Vertices]);
        }
        if data.particle_flags & 1 != 0 {
            graph
                .pass("particle_boxes", Work::ParticleBoxes)
                .reads(Usage::Build, &[Resource::Vertices])
                .writes(Usage::Build, &[Resource::Shapes]);
        }
    }

    pub(super) fn declare_particles(&self, declaring: &mut Declaring<'_>, data: &FrameData, push: PushData) {
        let Some(scene) = self.scene.as_ref().filter(|_| data.particle_count > 0) else {
            return;
        };
        let (t, now) = (&self.targets, self.history().0);
        let pool = [Resource::Buffer(scene.particles.pool), Resource::Vertices];
        let pool = &pool[..1 + usize::from(scene.particles.extras.wanted())];
        if data.pane == 0 {
            if scene.particles.spawns().next().is_some() {
                declaring
                    .graph
                    .pass("particle_spawn", Work::SpawnParticles { push })
                    .writes(Usage::Compute, pool);
            }
            let groups = [scene.particles.groups(), 1];
            let step = if self.steps_plainly() {
                let seen = images([t.depth[now], t.normals[now]]);
                declaring
                    .tracing("particle_step", Shader::ParticleStepPlain, push, groups)
                    .reads(Usage::Compute, &seen)
            } else {
                declaring.tracing("particle_step", Shader::ParticleStep, push, groups)
            };
            step.writes(Usage::Compute, pool);
        }
        declaring
            .graph
            .pass("particle_draw", draw(push, data.particle_count * QUAD))
            .reads(Usage::Shade, pool)
            .reads(Usage::Shade, &images([t.depth[now], t.fog_sum]))
            .reads(Usage::Shade, &[Resource::Buffer(self.exposure)])
            .writes(Usage::Target, &[image(t.frame.hdr)]);
        let extras = &scene.particles.extras;
        if extras.trails.used > 0 {
            let push = PushData { source: 2, ..push };
            declaring
                .graph
                .pass("particle_trails", draw(push, extras.trails.used * TRAIL))
                .reads(Usage::Shade, pool)
                .reads(Usage::Shade, &images([t.depth[now], t.fog_sum]))
                .reads(Usage::Shade, &[Resource::Buffer(self.exposure)])
                .writes(Usage::Target, &[image(t.frame.hdr)]);
        }
        if t.sea.is_none() || !scene.particles.glowing() || extras.is_traced() {
            return;
        }
        let push = PushData { source: 1, ..push };
        let seen = images([t.depth[now], t.normals[now], t.frame.material, t.fog_sum]);
        declaring
            .graph
            .pass("particle_mirror", draw(push, data.particle_count * QUAD))
            .reads(Usage::Shade, pool)
            .reads(Usage::Shade, &seen)
            .reads(Usage::Shade, &[Resource::Buffer(self.exposure)])
            .writes(Usage::Target, &[image(t.frame.hdr)]);
    }

    pub(super) fn declare_ripples(&self, declaring: &mut Declaring<'_>, push: PushData) {
        let Some(ripples) = self.ripples.as_ref().filter(|ripples| ripples.awake()) else {
            return;
        };
        let [now, before] = ripples.images();
        declaring
            .compute("ripples", Shader::Ripples, push, [SIDE / 8; 2])
            .reads(Usage::Compute, &[image(before)])
            .writes(Usage::Compute, &[image(now)]);
    }

    pub(super) fn declare_lines(&self, declaring: &mut Declaring<'_>, push: PushData, curved: bool) {
        let Some((pipeline, address)) = self.pipelines.flat(Flat::Lines).zip(self.line_records) else {
            return;
        };
        let count = self.lines.count();
        let pieces = if curved { LINE_PIECES } else { 1 };
        let work = Work::DrawLines {
            push: PushData {
                source: address as u32,
                target: (address >> 32) as u32,
                step_size: count as u32,
                ..push
            },
            pipeline,
            screen: self.screen(),
            vertices: count as u32 * QUAD * pieces,
        };
        declaring
            .graph
            .pass("lines", work)
            .reads(Usage::Shade, &[image(self.targets.depth[self.history().0])])
            .writes(Usage::Target, &[image(self.screen())]);
    }
}

fn shrink(size: [u32; 2], pixels: &[u8]) -> Result<(u32, Vec<u8>)> {
    let [mut width, mut height] = size.map(|side| side as usize);
    if width == 0 || height == 0 || pixels.len() != width * height * 4 {
        return Err(Error::new(
            "render.picture",
            "a picture needs 4 bytes for each pixel",
        ));
    }
    let mut data = pixels.to_vec();
    let (mut first, mut mips) = (0, 1);
    while width > 1 || height > 1 {
        let [across, down] = [(width / 2).max(1), (height / 2).max(1)];
        let next = data.len();
        for index in 0..across * down {
            let (x, y) = (index % across * 2, index / across * 2);
            let corners = [(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)]
                .map(|(x, y)| first + (y.min(height - 1) * width + x.min(width - 1)) * 4);
            let opacity: u32 = corners.iter().map(|corner| u32::from(data[corner + 3])).sum();
            for channel in 0..3 {
                let sum: u32 = corners
                    .iter()
                    .map(|corner| u32::from(data[corner + channel]) * u32::from(data[corner + 3]))
                    .sum();
                data.push(sum.checked_div(opacity).unwrap_or(0) as u8);
            }
            data.push((opacity / 4) as u8);
        }
        (first, width, height, mips) = (next, across, down, mips + 1);
    }
    Ok((mips, data))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smaller_pictures_ignore_the_color_of_clear_pixels() {
        let pixels = [[200, 100, 0, 255], [0, 0, 0, 0]].concat();
        let (mips, data) = shrink([2, 1], &pixels).unwrap();
        assert_eq!((mips, &data[8..]), (2, &[200, 100, 0, 127][..]));
        assert!(shrink([2, 2], &pixels).is_err());
    }
}
