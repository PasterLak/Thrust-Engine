use super::{FrameStats, Renderer, no_scene};
use crate::backdrops::Shown;
use crate::backend::{Aim, Backend, Target};
use crate::cascades::Eye;
use crate::decals::window;
use crate::effects::{Effects, Looks};
use crate::frame::{CASCADES, FAR, Frame, FrameCopy, FrameData, FrameInput, NEAR};
use crate::lamp_shadows::FRESH_FACES;
use crate::lamps::CELLS;
use crate::particles::Around;
use crate::passes;
use crate::scene::COPIES;
use crate::sky::luminance;
use crate::soil::Soil;
use crate::world::Moment;
use thrust_core::math::{Mat4, Vec3, Vec3Swizzles, Vec4};
use thrust_core::{Error, HostLayer, Result, bytemuck};
use thrust_scene::{BakedMood, Environment, Eyes, Haze, OwnAir, Sky, Studio, View};

const VACUUM_EXPOSURE: f32 = 0.2;
const OWN_AIR: [f32; 4] = [0.0, 0.0, 0.0, -1.0];
const DARK_EDGES: f32 = 0.45;
const MOST_VIEWS: usize = 4 + CASCADES + FRESH_FACES;
const MOST_ANGLES: usize = 6;
const WIND: f32 = 6.0;
const CLEAR_OF_MIRROR: f32 = 0.005;

struct Shot<'a> {
    eyes: &'a [Eye],
    layers: &'a [HostLayer],
    edges: f32,
    time: f32,
    delta: f32,
    reset: bool,
    bend: [f32; 4],
}

#[derive(Clone, Copy, PartialEq)]
enum Use {
    Probe(usize),
    Mirror(usize),
    Film(usize),
    Eye(usize),
}

#[derive(Clone, Copy)]
struct Angle {
    eye: Eye,
    matrix: Mat4,
    size: [u32; 2],
    view: usize,
    window: Option<[i32; 4]>,
    purpose: Use,
}

impl<B: Backend> Renderer<B> {
    pub fn render(&mut self, view: &View, environment: &Environment) -> Result<()> {
        let (eye, bend) = self.bent_eye(view)?;
        let shot = Shot {
            eyes: &[eye],
            layers: &[],
            edges: DARK_EDGES,
            time: view.time,
            delta: view.delta,
            reset: view.reset,
            bend,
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
            bend: [0.0; 4],
        };
        self.draw(&shot, environment)
    }

    fn light(&mut self, shot: &Shot<'_>, environment: &Environment) -> Result<(Sky, f32)> {
        let studio = &self.studio;
        if self.quality.studio {
            let sky = Sky {
                light: studio.light_direction,
                light_color: studio.light_color,
                light_angle: studio.light_angle,
                night: studio.lamps,
                ..environment.sky()
            };
            return Ok((sky, studio.exposure));
        }
        let scene = self.scene.as_ref().ok_or_else(no_scene)?;
        let head = shot.eyes[0].place;
        let space = self.globes.space();
        let sky = match space {
            Some(space) => space.sky(environment, self.origin.place(head)),
            None => environment.sky(),
        };
        let sky = match &self.backdrop {
            Some(backdrop) => backdrop.shine(sky),
            None => sky,
        };
        let sky = self.own_air.as_ref().map_or(sky, OwnAir::sky);
        let air = space.map_or(1.0, |space| space.air.clamp(0.0, 1.0));
        let lamps = scene.lamps.level(head, sky.night);
        let indoors = scene.shelter.indoors(head, shot.eyes[0].forward, lamps);
        let light = &mut self.sky;
        match (&self.own_air, &self.backdrop) {
            (Some(own), _) => light.borrow(
                [own.ambient, Vec3::ZERO, Vec3::ZERO, Vec3::ZERO],
                luminance(own.ambient),
            ),
            (None, Some(backdrop)) => light.borrow(backdrop.ambient(), backdrop.average()),
            (None, None) => light.update(&self.device, environment, &sky, shot.reset)?,
        }
        let exposure = light.expose(environment, &sky, indoors, shot.reset, shot.delta);
        let mood = BakedMood {
            sky: light.ambient,
            sun: sky.light,
            sun_color: sky.light_color,
            night: sky.night,
        };
        let scene = self.scene.as_mut().ok_or_else(no_scene)?;
        scene.shelter.update(&self.device, &scene.shelter_map, mood)?;
        if let Some(own) = &self.own_air {
            return Ok((sky, own.exposure));
        }
        Ok((sky, exposure.powf(air) * VACUUM_EXPOSURE.powf(1.0 - air)))
    }

    fn emit(&mut self, shot: &Shot<'_>, environment: &Environment, sky: &Sky) -> Result<()> {
        let scene = self.scene.as_mut().ok_or_else(no_scene)?;
        let ambient = self.sky.ambient;
        let (lamps, shelter, floors) = (&scene.lamps, &scene.shelter, &mut scene.floors);
        let shapes = &scene.meshes.shapes;
        let [x, z] = environment.wind_heading;
        let around = Around {
            wind: Vec3::new(x, 0.0, z) * (environment.wind * WIND),
            delta: shot.delta.min(0.1),
            light: &mut |place| {
                let day = (ambient[0] + ambient[2]).max(Vec3::ZERO) + sky.light_color * 0.5;
                day * shelter.openness(place) + lamps.glow_at(place, sky.night) * 0.5
            },
            floor: &mut |place| floors.below(place),
            body: &|mesh| shapes.get(mesh).map_or(0.0, |shape| shape.radius),
        };
        scene.particles.advance(&self.device, self.index, around)?;
        scene.float();
        Ok(())
    }

    fn draw(&mut self, shot: &Shot<'_>, environment: &Environment) -> Result<()> {
        self.device.make_current()?;
        if self.scene.is_none() {
            return Err(no_scene());
        }
        self.device.begin_frame()?;
        self.follow_budget()?;
        self.index = (self.index + 1) % COPIES;
        let (sky, exposure) = self.light(shot, environment)?;
        let studio = match &self.own_air {
            Some(own) if !self.quality.studio => Studio {
                sky: own.color,
                ambient: own.ambient,
                haze: Haze {
                    density: own.density,
                    ..Haze::default()
                },
                ..self.studio
            },
            _ => self.studio,
        };
        self.emit(shot, environment, &sky)?;
        let eye = self.origin.place(shot.eyes[0].place);
        self.globes.write(&self.device, self.index, eye)?;
        self.clouds.follow(&self.device, &shot.eyes[0])?;
        self.follow_ground(shot.eyes[0].place, false)?;
        self.follow_sun(shot.eyes[0].place, &sky);
        let whole = match shot.eyes {
            [alone] => *alone,
            eyes => Eye::around(eyes),
        };
        let head = shot.eyes.iter().map(|eye| eye.place).sum::<Vec3>() / shot.eyes.len() as f32;
        if shot.reset || sky.light_color.max_element() <= 0.0 {
            self.shadows.forget();
        }
        let mut fresh = [false; CASCADES];
        if sky.light_color.max_element() > 0.0 {
            fresh = self
                .shadows
                .update(&whole, sky.light, &self.quality, self.origin.anchor());
        }
        let scene = self.scene.as_mut().ok_or_else(no_scene)?;
        let device = &self.device;
        let mut volumes = [whole.volume(); MOST_VIEWS];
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
            anchor: self.origin.anchor().xz(),
        };
        let world = &mut scene.world;
        world.animate(&scene.meshes.shapes, &moment);
        scene.actors.flush(device, |instance, center, radius| {
            world.reshape(instance, center, radius);
        })?;
        scene.fit_members();
        let world = &mut scene.world;
        scene.meshes.flush(device, |mesh| world.stir_mesh(mesh))?;
        world.flush(device)?;
        let stirred = world.stirred();
        self.lamp_shadows
            .update(&scene.lamps, head, &whole.volume(), sky.night, stirred);
        world.settle();
        let first_lamp_face = views;
        for face in &self.lamp_shadows.fresh {
            volumes[views] = face.volume;
            views += 1;
        }

        let effects = device.limits().effects;
        let mut angles: [Option<Angle>; MOST_ANGLES] = [None; MOST_ANGLES];
        if effects && self.quality.reflections > 0 {
            let (face, eye) = self.probe.next(head);
            volumes[views] = eye.volume();
            angles[0] = Some(Angle {
                eye,
                matrix: eye.matrix(NEAR, FAR),
                size: [self.quality.reflections; 2],
                view: views,
                window: None,
                purpose: Use::Probe(face),
            });
            views += 1;
        }
        let mirror = scene.mirrors.choose(&scene.world, &whole, &volumes[0]);
        let mirror_view = views;
        let plane = mirror.as_ref().map(|mirror| mirror.plane);
        if let Some(plane) = plane {
            volumes[views] = whole.mirrored(plane).volume().before(plane);
            views += 1;
        }
        if effects && let [eye] = shot.eyes {
            let film = self.boards.next_film(eye.place, &volumes[0]);
            angles[1] = film.map(|(board, film)| {
                let eye = Eye::of_film(&film);
                volumes[views] = eye.volume();
                views += 1;
                Angle {
                    eye,
                    matrix: eye.matrix(NEAR, FAR),
                    size: film.size,
                    view: views - 1,
                    window: None,
                    purpose: Use::Film(board),
                }
            });
        }
        for (index, eye) in shot.eyes.iter().enumerate() {
            let matrix = eye.matrix(NEAR, FAR);
            let size = device.mirror_size();
            let shown = mirror.as_ref().and_then(|mirror| {
                let window = window(eye, matrix, &mirror.bounds, size)?;
                Some((mirror.plane, window))
            });
            if let Some((plane, window)) = shown {
                let mirrored = eye.mirrored(plane);
                let front = plane - Vec4::W * CLEAR_OF_MIRROR;
                angles[2 + index * 2] = Some(Angle {
                    eye: mirrored,
                    matrix: mirrored.matrix_before(front, NEAR, FAR),
                    size,
                    view: mirror_view,
                    window: Some(window),
                    purpose: Use::Mirror(index),
                });
            }
            angles[3 + index * 2] = Some(Angle {
                eye: *eye,
                matrix,
                size: device.inner(),
                view: 0,
                window: None,
                purpose: Use::Eye(index),
            });
        }
        let before = match shot.eyes {
            [eye] => self.before.replace(*eye).filter(|_| !shot.reset),
            _ => None,
        };
        let blurs = effects && self.quality.motion_blur > 0 && self.effects.motion_blur > 0.0;
        let effect = Effects {
            motion_blur: if blurs && before.is_some() {
                self.effects.motion_blur
            } else {
                0.0
            },
            occlusion: self.effects.occlusion * f32::from(u8::from(self.quality.occlusion)),
            shafts: self.effects.shafts * f32::from(u8::from(self.quality.shafts > 0)),
            sun_radius: self.effects.sun_radius * f32::from(u8::from(self.quality.soft_shadows)),
            ..self.effects
        };
        let before = before.unwrap_or(shot.eyes[0]);
        scene.world.cull(&volumes[..views], &moment);
        scene.world.mark_moved(effect.motion_blur > 0.0);
        let list = bytemuck::cast_slice(scene.world.visible());
        device.write_buffer(&scene.visible[self.index], 0, list)?;
        self.stats = FrameStats {
            gpu_milliseconds: self.stats.gpu_milliseconds,
            render_scale: device.inner()[1] as f32 / device.output()[1] as f32,
            ..FrameStats::default()
        };
        self.stats.count(scene, views);
        self.boards.sort(whole.place);

        let ready = effects && self.probe.is_ready();
        for (slot, angle) in angles.iter().flatten().enumerate() {
            if self.copies.len() <= self.index + slot * COPIES {
                for _ in 0..COPIES {
                    let copy = FrameCopy::new(device, self.quality.lamp_layers())?;
                    self.copies.push(copy);
                }
            }
            let copy = &self.copies[self.index + slot * COPIES];
            let eye = &angle.eye;
            scene
                .lamps
                .assign(eye, &eye.volume(), sky.night, &self.lamp_shadows);
            if scene.lamps.shown > 0 {
                self.stats.lamps = self.stats.lamps.max(scene.lamps.shown as u32);
                device.write_buffer(&copy.lamps, 0, bytemuck::bytes_of(&scene.lamps.data))?;
                let width = CELLS[0] * CELLS[2];
                let height = CELLS[1] * self.quality.lamp_layers() as usize;
                device.write_texture(&copy.cells, 0, [0, 0, width, height], &scene.lamps.cells)?;
            }
            let films = matches!(angle.purpose, Use::Film(_));
            let (is_eye, is_probe) = match angle.purpose {
                Use::Eye(_) | Use::Film(_) => (true, false),
                Use::Probe(_) => (false, true),
                Use::Mirror(_) => (false, false),
            };
            let number = |on: bool| if on { 1.0 } else { 0.0 };
            let data = FrameData::new(&FrameInput {
                time: shot.time,
                edges: if is_eye && !films {
                    shot.edges * effect.vignette
                } else {
                    0.0
                },
                lamps: scene.lamps.shown,
                shelter: scene.shelter.place(),
                matrix: angle.matrix,
                passing: [
                    number(!is_eye),
                    number(ready && !is_probe),
                    1.0 / self.quality.lamp_shadow_side as f32,
                    number(is_probe),
                ],
                mirror: plane.filter(|_| is_eye && !films).unwrap_or(Vec4::ZERO),
                probe: self.probe.data(self.quality.reflections),
                environment,
                sky: &sky,
                light: &self.sky,
                eye,
                cascades: self.shadows.cascades(),
                exposure: exposure * effect.exposure,
                looks: Looks {
                    effects: Effects {
                        occlusion: if is_eye && !films { effect.occlusion } else { 0.0 },
                        shafts: if is_probe { 0.0 } else { effect.shafts },
                        motion_blur: if films { 0.0 } else { effect.motion_blur },
                        ..effect
                    },
                    backdrop: match &self.own_air {
                        Some(_) => OWN_AIR,
                        None => self.backdrop.as_ref().map_or([0.0; 4], Shown::place),
                    },
                    before: before.matrix(NEAR, FAR),
                    moved: eye.place - before.place,
                    bend: shot.bend,
                },
                size: angle.size,
                shadow_side: self.quality.shadow_side,
                studio: &studio,
                anchor: self.origin.anchor(),
                far_shade: self.soil.as_ref().and_then(Soil::shade),
                space: self.globes.place(self.soil.as_ref().map_or(0, Soil::globe)),
            });
            device.write_buffer(&copy.frame, 0, bytemuck::bytes_of(&data))?;
        }

        let scene = &*scene;
        let soil = self.soil.as_ref();
        let soil = soil.filter(|soil| !soil.is_empty() && self.globes.slot(soil.globe()) == 0);
        let cast = soil.is_some();
        let mut started = false;
        for (slot, angle) in angles.iter().flatten().enumerate() {
            let frame = Frame {
                scene,
                copy: &self.copies[self.index + slot * COPIES],
                globes: &self.globes,
                cascades: self.shadows.cascades(),
                soil: soil.filter(|_| self.globes.space().is_some()),
                sky: match &self.backdrop {
                    Some(backdrop) => &backdrop.texture,
                    None => self.sky.texture(),
                },
                occludes: effects
                    && self.quality.occlusion
                    && effect.occlusion > 0.0
                    && matches!(angle.purpose, Use::Eye(_)),
                blurs: effect.motion_blur > 0.0 && matches!(angle.purpose, Use::Eye(_)),
                grades: effect.grades() || shot.bend[0] > 0.0,
                index: self.index,
                view: angle.view,
                shadows,
                lamp_faces: &self.lamp_shadows.fresh,
                first_lamp_face,
                boards: &self.boards,
                clouds: &self.clouds,
                eye: &angle.eye,
                matrix: angle.matrix,
                size: angle.size,
                window: angle.window,
            };
            let index = match angle.purpose {
                Use::Eye(index) | Use::Mirror(index) => index,
                Use::Probe(_) | Use::Film(_) => 0,
            };
            let device = &mut self.device;
            device.aim(Aim {
                eye: index,
                eyes: shot.eyes.len(),
                layer: shot.layers.get(index).copied(),
            })?;
            device.begin_drawing(&frame);
            if !std::mem::replace(&mut started, true) {
                passes::shadows(device, &frame)?;
            }
            match angle.purpose {
                Use::Probe(face) => passes::probe(device, &frame, face)?,
                Use::Mirror(_) => passes::scene(device, &frame, Target::Mirror, false)?,
                Use::Film(board) => {
                    passes::scene(device, &frame, Target::Film, false)?;
                    if let Some(texture) = self.boards.film_texture(board) {
                        device.keep_film(texture, angle.size);
                    }
                }
                Use::Eye(_) => {
                    passes::scene(device, &frame, Target::Scene, self.quality.early_depth)?;
                    device.end_drawing()?;
                }
            }
        }
        if let Some(soil) = self.soil.as_mut().filter(|_| cast) {
            soil.shade_drawn();
        }
        Ok(())
    }
}
