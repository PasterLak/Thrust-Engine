use super::eyes::{Camera, Moment};
use super::shaders::shader_compiler;
use super::{Renderer, View};
use crate::frame::PushData;
use crate::loading::{ROOM_GRID, ROOM_WORDS};
use crate::sun::Environment;
use thrust_core::bytemuck::{self, bytes_of};
use thrust_core::math::Vec3;
use thrust_core::{Error, Result};
use thrust_gpu::{BufferKind, Dispatch, Gpu, Groups};
use thrust_shader::Stage;

const STRIDE: usize = 12;

impl Renderer {
    pub fn bake_rooms(
        &mut self,
        gpu: &mut Gpu,
        view: &View,
        environment: &Environment,
        rounds: u32,
    ) -> Result<Vec<u32>> {
        let scene = self
            .scene
            .as_ref()
            .ok_or_else(|| Error::new("render.no_scene", "load a scene first"))?;
        let rooms = scene.room_count;
        let pipeline = gpu.create_pipelines(
            &shader_compiler(self.pipelines.own.as_deref())?.compile_all(&[("bake", Stage::Compute)])?,
            &[],
        )?[0];
        let bytes = ROOM_WORDS * 16;
        let sums = gpu.create_buffer(bytes as u64, BufferKind::Readback)?;
        let mut data = self.frame_data(
            gpu,
            &Camera::on_monitor(view, self.roll, 0.0, self.output),
            &Moment::of(view),
            environment,
        )?;
        data.bake = gpu.address(sums)?;
        data.raster = 0;
        let mut result = Vec::with_capacity(rooms as usize * ROOM_WORDS);
        for room in 0..rooms {
            gpu.wait_idle()?;
            gpu.write(sums, 0, &vec![0; bytes])?;
            for round in 0..rounds {
                gpu.wait_frame(&mut self.timings)?;
                let constants = self.constants[gpu.frame_slot()];
                gpu.write(constants, 0, bytes_of(&data))?;
                let push = PushData {
                    frame: gpu.address(constants)?,
                    source: room,
                    target: round,
                    step_size: 0,
                    filter_shadow: 0,
                };
                let mut commands = gpu.begin_frame()?;
                commands.dispatch(&Dispatch {
                    name: "bake",
                    pipeline,
                    push: bytes_of(&push),
                    groups: Groups::Count([
                        (ROOM_GRID[0] * ROOM_GRID[2]).div_ceil(8) as u32,
                        ROOM_GRID[1].div_ceil(8) as u32,
                    ]),
                })?;
                commands.submit()?;
            }
            gpu.wait_idle()?;
            let raw: Vec<[f32; 4]> = bytemuck::pod_collect_to_vec(&gpu.read(sums, bytes)?);
            result.extend(settle(&raw, rounds as f32));
        }
        gpu.release_buffer(sums)?;
        Ok(result)
    }
}

fn settle(raw: &[[f32; 4]], rounds: f32) -> Vec<u32> {
    let [width, height, depth] = ROOM_GRID;
    let mut light: Vec<Vec3> = raw.iter().map(|sum| Vec3::from_slice(sum) / rounds).collect();
    let mut known: Vec<bool> = raw
        .as_chunks::<STRIDE>()
        .0
        .iter()
        .map(|cell| cell[0][3] > rounds * 0.5)
        .collect();
    for _ in 0..6 {
        let before = known.clone();
        for index in (0..known.len()).filter(|index| !before[*index]) {
            let (x, y, z) = (index % width, index / width % height, index / (width * height));
            let mut near = Vec::with_capacity(6);
            near.extend((x > 0).then(|| index - 1));
            near.extend((x + 1 < width).then_some(index + 1));
            near.extend((y > 0).then(|| index - width));
            near.extend((y + 1 < height).then_some(index + width));
            near.extend((z > 0).then(|| index - width * height));
            near.extend((z + 1 < depth).then_some(index + width * height));
            near.retain(|other| before[*other]);
            if near.is_empty() {
                continue;
            }
            for word in 0..STRIDE {
                let sum: Vec3 = near.iter().map(|other| light[other * STRIDE + word]).sum();
                light[index * STRIDE + word] = sum / near.len() as f32;
            }
            known[index] = true;
        }
    }
    light.into_iter().map(pack).collect()
}

fn pack(light: Vec3) -> u32 {
    let light = light.max(Vec3::ZERO);
    let peak = light.max_element().clamp(1e-7, 100.0);
    let exponent = (peak.log2().floor() as i32 + 1 - 9 + 24).clamp(0, 31);
    let scale = (exponent as f32 - 24.0).exp2();
    let [r, g, b] = (light / scale)
        .to_array()
        .map(|channel| (channel.round() as u32).min(511));
    r | g << 9 | b << 18 | (exponent as u32) << 27
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unpack(packed: u32) -> Vec3 {
        let scale = ((packed >> 27) as f32 - 24.0).exp2();
        Vec3::new(
            (packed & 511) as f32,
            (packed >> 9 & 511) as f32,
            (packed >> 18 & 511) as f32,
        ) * scale
    }

    #[test]
    fn packed_light_keeps_its_value() {
        for light in [
            Vec3::new(1.0, 0.5, 0.25),
            Vec3::new(0.003, 0.002, 0.0),
            Vec3::splat(17.0),
        ] {
            let error = (unpack(pack(light)) - light).abs().max_element();
            assert!(error <= light.max_element() / 250.0, "{light} {error}");
        }
        assert_eq!(unpack(pack(Vec3::ZERO)), Vec3::ZERO);
    }

    #[test]
    fn a_buried_cell_takes_the_light_around_it() {
        let mut raw = vec![[2.0, 2.0, 2.0, 1.0]; ROOM_WORDS];
        let middle = (9 * ROOM_GRID[1] + 9) * ROOM_GRID[0] + 9;
        raw[middle * STRIDE..(middle + 1) * STRIDE].fill([0.0; 4]);
        let settled = settle(&raw, 1.0);
        assert!((unpack(settled[middle * STRIDE]).x - 2.0).abs() < 0.01);
    }
}
