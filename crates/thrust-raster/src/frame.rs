use crate::backend::{Backend, BufferKind, BufferUse, Filter, Pixels, TextureLayout};
use crate::boards::Boards;
use crate::cascades::{Cascade, Eye};
use crate::decals::Paint;
use crate::effects::Looks;
use crate::globes::Globes;
use crate::lamp_shadows::FreshFace;
use crate::lamps::{CELLS, LampData, slices};
use crate::materials::{Layer, SurfaceData};
use crate::meshes::{Batch, Part};
use crate::probe::FACES;
use crate::scene::Scene;
use crate::sky::SkyLight;
use crate::soil::Soil;
use crate::splats::{Clouds, ShownSplats};
use thrust_core::Result;
use thrust_core::bytemuck::{Pod, Zeroable};
use thrust_core::math::{Mat4, Vec2, Vec3, Vec4};
use thrust_scene::{Environment, Sky, Studio};

pub const CASCADES: usize = 4;
pub const NEAR: f32 = 0.1;
pub const FAR: f32 = 6000.0;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct FrameData {
    view_projection: Mat4,
    cascades: [Mat4; CASCADES],
    ambient: [[f32; 4]; 4],
    splits: [f32; CASCADES],
    cascade_texels: [f32; CASCADES],
    eye: Vec3,
    time: f32,
    right: Vec3,
    tan_x: f32,
    up: Vec3,
    tan_y: f32,
    forward: Vec3,
    exposure: f32,
    light: Vec3,
    night: f32,
    light_color: Vec3,
    cloud_cover: f32,
    sun: Vec3,
    snow: f32,
    moon: Vec3,
    wetness: f32,
    wind_heading: [f32; 2],
    wind: f32,
    mist: f32,
    size: Vec2,
    cell_scale: f32,
    cell_bias: f32,
    rain: f32,
    snowfall: f32,
    shadow_texel: f32,
    edges: f32,
    axis: Vec3,
    lamps: f32,
    shelter: [[f32; 4]; 2],
    passing: [f32; 4],
    mirror: Vec4,
    probe: [[f32; 4]; FACES],
    studio: StudioData,
    anchor: [f32; 4],
    space: [f32; 4],
    far_shade: [f32; 16],
    far_shade_info: [f32; 4],
    gain: [f32; 4],
    backdrop: [f32; 4],
    looks: [f32; 4],
    moved: [f32; 4],
    before: Mat4,
    bend: [f32; 4],
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct StudioData {
    sky: Vec3,
    pit_glow: f32,
    ambient: Vec3,
    haze_density: f32,
    pit_center: Vec3,
    shadow_glow: f32,
    haze_color: Vec3,
    haze_height: f32,
    beam_base: Vec3,
    beam_radius: f32,
    beam_color: Vec3,
    beam_height: f32,
}

pub(crate) struct FrameCopy<B: Backend> {
    pub frame: B::Buffer,
    pub lamps: B::Buffer,
    pub cells: B::Texture,
}

pub struct Frame<'a, B: Backend> {
    pub(crate) scene: &'a Scene<B>,
    pub(crate) copy: &'a FrameCopy<B>,
    pub(crate) sky: &'a B::Texture,
    pub(crate) index: usize,
    pub(crate) view: usize,
    pub(crate) shadows: [Option<usize>; CASCADES],
    pub(crate) lamp_faces: &'a [FreshFace],
    pub(crate) first_lamp_face: usize,
    pub(crate) boards: &'a Boards<B>,
    pub(crate) clouds: &'a Clouds<B>,
    pub(crate) globes: &'a Globes<B>,
    pub(crate) soil: Option<&'a Soil<B>>,
    pub(crate) cascades: &'a [Option<Cascade>; CASCADES],
    pub(crate) eye: &'a Eye,
    pub(crate) matrix: Mat4,
    pub(crate) size: [u32; 2],
    pub(crate) window: Option<[i32; 4]>,
    pub(crate) occludes: bool,
    pub(crate) blurs: bool,
    pub(crate) grades: bool,
}

pub(crate) struct FrameInput<'a, B: Backend> {
    pub time: f32,
    pub edges: f32,
    pub lamps: usize,
    pub shelter: [[f32; 4]; 2],
    pub matrix: Mat4,
    pub passing: [f32; 4],
    pub mirror: Vec4,
    pub probe: [[f32; 4]; FACES],
    pub environment: &'a Environment,
    pub sky: &'a Sky,
    pub light: &'a SkyLight<B>,
    pub eye: &'a Eye,
    pub cascades: &'a [Option<Cascade>; CASCADES],
    pub exposure: f32,
    pub looks: Looks,
    pub size: [u32; 2],
    pub shadow_side: u32,
    pub studio: &'a Studio,
    pub anchor: Vec3,
    pub space: [f32; 4],
    pub far_shade: Option<Cascade>,
}

impl StudioData {
    fn new(studio: &Studio) -> Self {
        Self {
            sky: studio.sky,
            pit_glow: studio.pit_glow,
            ambient: studio.ambient,
            haze_density: studio.haze.density,
            pit_center: studio.pit_center,
            shadow_glow: studio.shadow_glow,
            haze_color: studio.haze.color,
            haze_height: studio.haze.height,
            beam_base: studio.beam.base,
            beam_radius: studio.beam.radius,
            beam_color: studio.beam.color,
            beam_height: studio.beam.height,
        }
    }
}

impl FrameData {
    pub(crate) fn new<B: Backend>(input: &FrameInput<B>) -> Self {
        let (eye, sky, environment) = (input.eye, input.sky, input.environment);
        let effects = &input.looks.effects;
        let mut data = Self::zeroed();
        for (index, cascade) in input.cascades.iter().enumerate() {
            if let Some(cascade) = cascade {
                data.cascades[index] = cascade.matrix;
                data.splits[index] = cascade.end;
                data.cascade_texels[index] = cascade.texel;
            }
        }
        let covered = environment.rain.max(environment.snowfall * 0.8);
        let [cell_scale, cell_bias] = slices();
        Self {
            view_projection: input.matrix,
            ambient: input
                .light
                .ambient
                .map(|color| (color * input.space[1]).extend(0.0).to_array()),
            eye: eye.place,
            time: input.time,
            right: eye.right,
            tan_x: eye.tan[0],
            up: eye.up,
            tan_y: eye.tan[1],
            forward: eye.forward,
            exposure: input.exposure,
            light: sky.light,
            night: sky.night,
            light_color: sky.light_color,
            cloud_cover: environment.cloud_cover + (0.97 - environment.cloud_cover) * covered,
            sun: sky.sun,
            snow: environment.snow,
            moon: sky.moon,
            wetness: environment.wetness,
            wind_heading: environment.wind_heading,
            wind: environment.wind,
            mist: environment.mist,
            size: Vec2::new(input.size[0] as f32, input.size[1] as f32),
            cell_scale,
            cell_bias,
            rain: environment.rain,
            snowfall: environment.snowfall,
            shadow_texel: 1.0 / input.shadow_side as f32,
            edges: input.edges,
            axis: eye.axis(),
            lamps: input.lamps as f32,
            shelter: input.shelter,
            passing: input.passing,
            mirror: input.mirror,
            probe: input.probe,
            studio: StudioData::new(input.studio),
            anchor: input.anchor.extend(0.0).to_array(),
            space: input.space,
            far_shade: input
                .far_shade
                .map_or(Mat4::IDENTITY, |shade| shade.matrix)
                .to_cols_array(),
            far_shade_info: input
                .far_shade
                .map_or([0.0; 4], |shade| [shade.texel, 1.0, 0.0, 0.0]),
            gain: effects.gain().extend(effects.saturation).to_array(),
            backdrop: input.looks.backdrop,
            looks: [
                effects.occlusion,
                effects.air(),
                effects.sun_radius.tan(),
                effects.contrast,
            ],
            moved: input.looks.moved.extend(effects.motion_blur).to_array(),
            before: input.looks.before,
            bend: input.looks.bend,
            ..data
        }
    }
}

impl<'a, B: Backend> Frame<'a, B> {
    pub(crate) fn shadows(&self) -> impl Iterator<Item = (usize, usize)> + use<B> {
        let views = self.shadows.into_iter().enumerate();
        views.filter_map(|(layer, view)| view.map(|view| (layer, view)))
    }

    pub(crate) fn boards(&self) -> impl Iterator<Item = (&'a B::Texture, Mat4, f32)> {
        self.boards.shown(self.eye, self.matrix)
    }

    pub(crate) fn clouds(&self) -> impl Iterator<Item = ShownSplats<'a, B>> {
        self.clouds.shown()
    }

    pub(crate) fn lamp_faces(&self) -> impl Iterator<Item = (usize, Mat4, usize)> + use<'a, B> {
        let faces = self.lamp_faces.iter().zip(self.first_lamp_face..);
        faces.map(|(face, view)| (face.layer, face.matrix, view))
    }

    pub(crate) fn paints(&self) -> impl Iterator<Item = (Paint, &'a [u32])> {
        self.scene.decals.shown(self.eye, self.matrix, self.size)
    }

    pub(crate) fn painted_parts(&self, instance: u32) -> impl Iterator<Item = &'a Part> + use<'a, B> {
        let mesh = self.scene.world.mesh_of(instance as usize) as u32;
        self.scene.meshes.parts_of(mesh).filter(|part| {
            let look = part.look;
            part.indices > 0 && look.layer() == Layer::Solid && !look.cutout && !look.skinned
        })
    }

    pub(crate) fn particles(&self) -> Option<(&'a B::Buffer, &'a B::Buffer, u32)> {
        self.scene.particles.shown(self.index)
    }

    pub(crate) fn trails(&self) -> Option<(&'a B::Buffer, &'a B::Buffer, u32)> {
        self.scene.particles.trails(self.index)
    }

    pub(crate) fn casting_particles(&self) -> Option<(&'a B::Buffer, &'a B::Buffer, u32)> {
        self.particles().filter(|_| self.scene.particles.casts())
    }

    pub(crate) fn particles_around(&self) -> bool {
        self.scene.particles.is_seen_around()
    }

    pub fn occludes(&self) -> bool {
        self.occludes
    }

    pub fn blurs(&self) -> bool {
        self.blurs
    }

    pub fn grades(&self) -> bool {
        self.grades
    }

    pub fn size(&self) -> [u32; 2] {
        self.size
    }

    pub fn window(&self) -> Option<[i32; 4]> {
        self.window
    }

    pub fn frame(&self) -> &'a B::Buffer {
        &self.copy.frame
    }

    pub fn lamps(&self) -> &'a B::Buffer {
        &self.copy.lamps
    }

    pub fn cells(&self) -> &'a B::Texture {
        &self.copy.cells
    }

    pub fn shelter(&self) -> &'a B::Texture {
        &self.scene.shelter_map
    }

    pub fn matrix(&self) -> Mat4 {
        self.matrix
    }

    pub fn globes(&self) -> &'a B::Buffer {
        self.globes.buffer(self.index)
    }

    pub fn sky(&self) -> &'a B::Texture {
        self.sky
    }

    pub fn instances(&self) -> &'a B::Texture {
        self.scene.world.map()
    }

    pub fn bones_and_morphs(&self) -> [&'a B::Texture; 2] {
        self.scene.actors.maps()
    }

    pub fn visible(&self) -> &'a B::Buffer {
        &self.scene.visible[self.index]
    }

    pub fn vertices(&self) -> &'a B::Buffer {
        &self.scene.meshes.vertices
    }

    pub fn indices(&self) -> &'a B::Buffer {
        &self.scene.meshes.indices
    }

    pub fn influences(&self) -> &'a B::Buffer {
        &self.scene.meshes.influences
    }

    pub fn surface(&self, material: u32) -> (&'a B::Buffer, usize, usize) {
        let materials = &self.scene.materials;
        let offset = material as usize * materials.stride;
        (&materials.surfaces, offset, size_of::<SurfaceData>())
    }

    pub fn textures(&self, material: u32) -> [&'a B::Texture; 3] {
        self.scene.materials.textures(material as usize)
    }

    pub fn batches(&self, view: usize, layer: Layer) -> impl Iterator<Item = Batch<'a>> + use<'a, B> {
        self.scene.batches(view, layer)
    }
}

impl<B: Backend> FrameCopy<B> {
    pub fn new(device: &B, lamp_layers: u32) -> Result<Self> {
        let size = [(CELLS[0] * CELLS[2]) as u32, CELLS[1] as u32 * lamp_layers];
        let cells = TextureLayout::plain(Pixels::Cells, size, Filter::Exact, None);
        Ok(Self {
            frame: device.buffer(BufferKind::Uniforms, size_of::<FrameData>(), BufferUse::PerFrame)?,
            lamps: device.buffer(BufferKind::Uniforms, size_of::<LampData>(), BufferUse::PerFrame)?,
            cells: device.texture(cells)?,
        })
    }

    pub fn delete(self, device: &B) {
        device.delete_buffer(self.frame);
        device.delete_buffer(self.lamps);
        device.delete_texture(self.cells);
    }

    pub fn bytes(&self) -> usize {
        B::buffer_bytes(&self.frame) + B::buffer_bytes(&self.lamps) + B::texture_bytes(&self.cells)
    }
}
