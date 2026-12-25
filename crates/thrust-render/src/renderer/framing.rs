use super::projection::{halton, projection};
use super::{Renderer, View};
use crate::frame::FrameData;
use crate::studio::StudioData;
use crate::sun::Environment;
use thrust_core::bytemuck::Zeroable;
use thrust_core::math::{Vec2, Vec3};
use thrust_core::{Error, Result};
use thrust_gpu::{Gpu, ImageId};

impl Renderer {
    pub(super) fn frame_data(&self, gpu: &Gpu, view: &View, environment: &Environment) -> Result<FrameData> {
        let scene = self
            .scene
            .as_ref()
            .ok_or_else(|| Error::new("render.no_scene", "load a scene first"))?;
        let sky = environment.sky();
        let (now, before) = ((self.index & 1) as usize, (self.index & 1 ^ 1) as usize);
        let size = self.internal_size();
        let reservoirs = match &self.reservoirs {
            Some(reservoirs) => reservoirs.addresses(gpu, now)?,
            None => [0; 2],
        };
        let neural = self.targets.frame.neural.map(ImageId::slot);
        let guides = self.targets.frame.guides.map(ImageId::slot);
        let overlay = self.overlay.filter(|_| self.overlay_visible);
        let aspect = self.output[0] as f32 / self.output[1] as f32;
        let tan_y = (view.vertical_fov * 0.5).tan();
        let level = view.forward.cross(Vec3::Y).normalize();
        let (sin, cos) = self.roll.sin_cos();
        let right = level * cos + level.cross(view.forward) * sin;
        let up = right.cross(view.forward);
        let view_projection = projection(view.eye, right / (tan_y * aspect), up / tan_y, view.forward);
        let ratio = self.output[0] as f32 / size[0] as f32;
        let reconstructing = self.reconstructing();
        let phases = ((8.0 * ratio * ratio).ceil() as u32).max(if reconstructing { 64 } else { 1 });
        let phase = self.index % phases + 1;
        let targets = &self.targets;
        let mut data = FrameData {
            view_projection,
            previous_view_projection: view_projection,
            eye: view.eye,
            time: view.time,
            right,
            tan_x: tan_y * aspect,
            up,
            tan_y,
            forward: view.forward,
            index: self.index,
            previous_eye: view.eye,
            delta: view.delta,
            jitter: Vec2::new(halton(phase, 2) - 0.5, halton(phase, 3) - 0.5),
            size,
            previous_size: size,
            output_size: self.output,
            light_direction: sky.light,
            light_angle: sky.light_angle,
            light_color: sky.light_color,
            night: sky.night,
            sun_direction: sky.sun,
            cloud_cover: environment.cloud_cover
                + (0.97 - environment.cloud_cover) * environment.rain.max(environment.snowfall * 0.8),
            moon_direction: sky.moon,
            light_count: scene.light_count,
            geometries: gpu.address(scene.geometries)?,
            materials: gpu.address(scene.textures.materials)?,
            lights: gpu.address(scene.lights)?,
            exposure: gpu.address(self.exposure)?,
            instances: gpu.address(scene.instances)?,
            animated: gpu.address(scene.animated)?,
            previous_transforms: gpu.address(scene.previous)?,
            deforms: gpu.address(scene.deforms)?,
            overlay: match overlay {
                Some((buffers, _)) => gpu.address(buffers[gpu.frame_slot()])?,
                None => 0,
            },
            feedback: gpu.address(scene.textures.feedback)?,
            rooms: gpu.address(scene.rooms)?,
            room_light: gpu.address(scene.room_light)?,
            bake: 0,
            depth: targets.depth[now].slot(),
            previous_depth: targets.depth[before].slot(),
            normals: targets.normals[now].slot(),
            previous_normals: targets.normals[before].slot(),
            albedo: targets.frame.albedo.slot(),
            material: targets.frame.material.slot(),
            motion: targets.frame.motion.slot(),
            light: targets.frame.light.slot(),
            light_history: targets.light_history[before].slot(),
            next_light_history: targets.light_history[now].slot(),
            moments: targets.moments[now].slot(),
            previous_moments: targets.moments[before].slot(),
            filter_a: targets.frame.filter_a.slot(),
            filter_b: targets.frame.filter_b.slot(),
            hdr: targets.frame.hdr.slot(),
            resolved: targets.resolved[now].slot(),
            previous_resolved: targets.resolved[before].slot(),
            sky: targets.sky.slot(),
            screen: self.screen().slot(),
            reset: 1,
            debug: view.debug,
            resolved_mips: targets.resolved_mips,
            rain: environment.rain,
            wetness: environment.wetness,
            instance_count: scene.instance_count - scene.guides.unused() as u32,
            shelter: targets.shelter.slot(),
            fog: targets.fog[now].slot(),
            previous_fog: targets.fog[before].slot(),
            fog_sum: targets.fog_sum.slot(),
            wind: environment.wind,
            previous_time: view.time,
            mist: environment.mist * self.settings.fog + (self.settings.fog - 1.0).max(0.0) * 0.5,
            features: self.settings.features()
                | u32::from(reconstructing) << 8
                | u32::from(reservoirs[0] != 0) << 9
                | u32::from(self.settings.lean) << 10,
            brightness: self.settings.brightness * (1.0 + self.flash),
            fill: self.settings.fill,
            sky_turn: self.sky_pace.turn,
            sky_row: self.sky_pace.first * 8,
            sky_time: self.sky_pace.time,
            overlay_size: overlay.map_or([0; 2], |(_, size)| size),
            neural_size: self.neural_size.unwrap_or([0; 2]),
            neural_color: neural[0],
            neural_motion: neural[1],
            neural_output: neural[2],
            picture_filter: self.settings.filter as u32,
            filter_strength: self.settings.filter_strength,
            cloud_noise: targets.cloud_noise.slot(),
            anisotropy: self.settings.sampler(),
            sharpness: self.settings.sharpness,
            wind_heading: environment.wind_heading,
            guide_diffuse: guides[0],
            guide_specular: guides[1],
            guide_normals: guides[2],
            guide_distance: guides[3],
            reservoirs: reservoirs[0],
            previous_reservoirs: reservoirs[1],
            sea: targets.sea.map_or([0; 3], |sea| sea.waves.map(ImageId::slot)),
            sea_work: targets.sea.map_or([0; 2], |sea| sea.work.map(ImageId::slot)),
            picture: targets.resolved[now].slot(),
            lens_tiles: 0,
            shutter: 0.0,
            aperture: 0.0,
            paper_white: 0.0,
            samples: 0,
            focus: 0.0,
            accumulated: 0,
            tracks: match &scene.tracks {
                Some(tracks) => tracks.address(gpu)?,
                None => 0,
            },
            guides: scene.guides.address(gpu)?,
            raster: match self.clusters() {
                Some(clusters) => gpu.address(clusters.work)?,
                None => 0,
            },
            visibility: targets.frame.visibility.slot(),
            drawn_depth: targets.frame.drawn_depth.slot(),
            volumes: 0,
            volume_count: 0,
            aurora: environment.aurora,
            snow: environment.snow,
            snowfall: environment.snowfall,
            shroud: match &self.shroud {
                Some(shroud) => shroud.address(gpu)?,
                None => 0,
            },
            ruts: match &self.ruts {
                Some(ruts) => ruts.address(gpu)?,
                None => 0,
            },
            sprites: match &self.sprites {
                Some(sprites) => sprites.address(gpu)?,
                None => 0,
            },
            shadows: 0,
            spare: [0; 2],
            studio: StudioData::zeroed(),
        };
        if let Some(studio) = &self.studio {
            studio.apply(&mut data);
        }
        if let Some(previous) = &self.previous
            && !view.reset
        {
            data.previous_view_projection = previous.view_projection;
            data.previous_eye = previous.eye;
            data.previous_time = previous.time;
            data.previous_size = previous.size;
            data.reset = 0;
        }
        Ok(data)
    }
}
