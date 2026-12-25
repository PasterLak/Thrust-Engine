use super::{FrameStats, Renderer, no_scene};
use crate::backend::{Aim, Backend};
use crate::cascades::Eye;
use crate::frame::{CASCADES, Frame, FrameCopy, FrameData, FrameInput};
use crate::lamps::CELLS;
use crate::passes;
use crate::scene::COPIES;
use crate::sky::Indoors;
use crate::world::Moment;
use thrust_core::{Error, HostLayer, Result, bytemuck};
use thrust_scene::{Environment, Eyes, Sky, View};

const DARK_EDGES: f32 = 0.45;

struct Shot<'a> {
    eyes: &'a [Eye],
    layers: &'a [HostLayer],
    edges: f32,
    time: f32,
    delta: f32,
    reset: bool,
}

impl<B: Backend> Renderer<B> {
    pub fn render(&mut self, view: &View, environment: &Environment) -> Result<()> {
        let shot = Shot {
            eyes: &[Eye::on_monitor(view, self.device.output())],
            layers: &[],
            edges: DARK_EDGES,
            time: view.time,
            delta: view.delta,
            reset: view.reset,
        };
        self.draw(&shot, environment)
    }

    pub fn render_eyes(
        &mut self,
        view: &Eyes<'_>,
        layers: &[HostLayer; 2],
        environment: &Environment,
    ) -> Result<()> {
        let [left, right] = view.eyes else {
            return Err(Error::new("raster.eyes", "a headset has two eyes"));
        };
        let shot = Shot {
            eyes: &[left.into(), right.into()],
            layers,
            edges: 0.0,
            time: view.time,
            delta: view.delta,
            reset: view.reset,
        };
        self.draw(&shot, environment)
    }

    fn draw(&mut self, shot: &Shot<'_>, environment: &Environment) -> Result<()> {
        self.device.make_current()?;
        if self.scene.is_none() {
            return Err(no_scene());
        }
        self.device.begin_frame()?;
        self.follow_budget()?;
        while self.copies.len() < COPIES * shot.eyes.len() {
            let copy = FrameCopy::new(&self.device, self.quality.lamp_layers())?;
            self.copies.push(copy);
        }
        let scene = self.scene.as_mut().ok_or_else(no_scene)?;
        let device = &self.device;
        let studio = &self.studio;
        let (sky, exposure) = if self.quality.studio {
            let sky = Sky {
                light: studio.light_direction,
                light_color: studio.light_color,
                light_angle: studio.light_angle,
                night: studio.lamps,
                ..environment.sky()
            };
            (sky, studio.exposure)
        } else {
            let sky = environment.sky();
            let head = shot.eyes[0].place;
            let indoors = Indoors {
                open: scene.shelter.openness(head),
                level: scene.lamps.level(head, sky.night),
            };
            let light = &mut self.sky;
            let exposure = light.update(device, environment, &sky, indoors, shot.reset, shot.delta)?;
            (sky, exposure)
        };
        let whole = match shot.eyes {
            [alone] => *alone,
            eyes => Eye::around(eyes),
        };
        if shot.reset || sky.light_color.max_element() <= 0.0 {
            self.shadows.forget();
        }
        let mut fresh = [false; CASCADES];
        if sky.light_color.max_element() > 0.0 {
            fresh = self.shadows.update(&whole, sky.light, &self.quality);
        }
        let mut volumes = [whole.volume(); CASCADES + 1];
        let mut shadows = [None; CASCADES];
        let mut views = 1;
        for (layer, cascade) in self.shadows.cascades().iter().enumerate() {
            if let Some(cascade) = cascade.filter(|_| fresh[layer]) {
                volumes[views] = cascade.volume;
                shadows[layer] = Some(views);
                views += 1;
            }
        }
        let moment = Moment {
            eye: whole.place,
            time: shot.time,
            pixels: device.inner()[1] as f32 / (shot.eyes[0].tan[1] * self.quality.smallest_pixels),
            environment,
        };
        let world = &mut scene.world;
        world.animate(&scene.meshes.shapes, &moment);
        scene.actors.flush(device, |instance, center, radius| {
            world.reshape(instance, center, radius);
        })?;
        world.flush(device)?;
        scene.meshes.flush(device)?;
        world.cull(&volumes[..views], &moment);

        self.index = (self.index + 1) % COPIES;
        let list = bytemuck::cast_slice(&scene.world.visible);
        device.write_buffer(&scene.visible[self.index], 0, list)?;
        self.stats = FrameStats {
            gpu_milliseconds: self.stats.gpu_milliseconds,
            render_scale: device.inner()[1] as f32 / device.output()[1] as f32,
            ..FrameStats::default()
        };
        self.boards.sort(whole.place);
        for (index, eye) in shot.eyes.iter().enumerate() {
            let device = &self.device;
            let copy = &self.copies[self.index + index * COPIES];
            scene.lamps.assign(eye, &eye.volume(), sky.night);
            if scene.lamps.shown > 0 {
                self.stats.lamps = self.stats.lamps.max(scene.lamps.shown as u32);
                device.write_buffer(&copy.lamps, 0, bytemuck::bytes_of(&scene.lamps.data))?;
                let width = CELLS[0] * CELLS[2];
                let height = CELLS[1] * self.quality.lamp_layers() as usize;
                device.write_texture(&copy.cells, 0, [0, 0, width, height], &scene.lamps.cells)?;
            }
            let data = FrameData::new(&FrameInput {
                time: shot.time,
                edges: shot.edges,
                lamps: scene.lamps.shown,
                shelter: scene.shelter.place(),
                environment,
                sky: &sky,
                light: &self.sky,
                eye,
                cascades: self.shadows.cascades(),
                exposure,
                size: device.inner(),
                shadow_side: self.quality.shadow_side,
                studio,
            });
            device.write_buffer(&copy.frame, 0, bytemuck::bytes_of(&data))?;
            let frame = Frame {
                scene,
                copy,
                sky: self.sky.texture(),
                index: self.index,
                shadows: if index == 0 { shadows } else { [None; CASCADES] },
                views: if index == 0 { views } else { 1 },
                boards: &self.boards,
                eye,
            };
            self.stats.count(&frame);
            self.device.aim(Aim {
                eye: index,
                eyes: shot.eyes.len(),
                layer: shot.layers.get(index).copied(),
            })?;
            passes::draw(&mut self.device, &frame, self.quality.early_depth)?;
        }
        Ok(())
    }
}
