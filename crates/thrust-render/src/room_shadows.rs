use crate::Lamp;
use crate::frame::FrameData;
use crate::lamp_maps::{ATLAS, LAMP_LIMIT, LampMaps, LampShadow, Shape, Sphere, TILES};
use crate::lamp_view::{LampView, Pyramid};
use crate::scene::{Instance, Motion, SceneDesc};
use thrust_asset::bounding_sphere;
use thrust_core::Result;
use thrust_core::bytemuck::{Pod, Zeroable, bytes_of};
use thrust_core::math::{Affine3A, Vec2, Vec3};
use thrust_gpu::{BufferId, BufferKind, Format, Gpu, ImageDesc, ImageId};

const LIMIT: u32 = 1 << 13;
const CANDIDATES: u32 = 1 << 19;
const ITEM_BYTES: u64 = 8;
const ROW: u32 = 256;
const CASTERS: u32 = 1;
const MOVES: usize = 256;
const OPEN: f32 = -2.0;
const EVERYWHERE: Sphere = Sphere {
    center: Vec3::ZERO,
    radius: 1e6,
};

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct LampHead {
    groups: [u32; 4],
    candidate_count: u32,
    candidate_limit: u32,
    limit: u32,
    view_count: u32,
    items: u64,
    candidates: u64,
    drawn: [[u32; 2]; TILES],
    draws: [[[u32; 3]; 2]; TILES],
    views: [LampView; TILES],
    maps: [LampShadow; LAMP_LIMIT],
}

struct Body {
    sphere: Sphere,
    casts: bool,
    place: Option<Affine3A>,
}

pub(crate) struct RoomShadows {
    lamps: Vec<Option<Shape>>,
    bodies: Vec<Body>,
    moves: Vec<Sphere>,
    restless: bool,
    maps: LampMaps,
    head: Box<LampHead>,
    pub buffers: Option<(BufferId, ImageId)>,
}

fn shape(lamp: &Lamp) -> Option<Shape> {
    if lamp.color.max_element() <= 0.0 || lamp.panel.is_some() {
        return None;
    }
    let plain = Shape {
        position: lamp.position,
        direction: Vec3::NEG_Y,
        up: Vec3::X,
        reach: lamp.radius,
        clearance: lamp.clearance,
        edge: OPEN,
        spread: 1.0,
    };
    Some(lamp.spot.map_or(plain, |spot| {
        let direction = spot.direction.normalize_or(Vec3::NEG_Y);
        let side = direction
            .cross(spot.up)
            .try_normalize()
            .unwrap_or_else(|| direction.any_orthonormal_vector());
        let edge = spot.outer.cos();
        let held = edge.max(0.05);
        Shape {
            direction,
            up: side.cross(direction),
            edge,
            spread: held / (1.0 - held * held).max(1e-4).sqrt(),
            ..plain
        }
    }))
}

impl Body {
    fn new(sphere: Sphere, instance: &Instance) -> Self {
        Self {
            sphere,
            casts: instance.visibility.mask() & CASTERS != 0,
            place: Some(instance.transform),
        }
    }

    fn at(&self, place: &Affine3A) -> Sphere {
        let axes = place.matrix3;
        let stretch = [axes.x_axis, axes.y_axis, axes.z_axis].map(|axis| axis.length_squared());
        Sphere {
            center: place.transform_point3(self.sphere.center),
            radius: self.sphere.radius * stretch.into_iter().fold(0.0, f32::max).sqrt(),
        }
    }
}

impl RoomShadows {
    pub fn new() -> Self {
        Self {
            lamps: Vec::new(),
            bodies: Vec::new(),
            moves: Vec::with_capacity(MOVES),
            restless: false,
            maps: LampMaps::new(),
            head: Box::new(LampHead::zeroed()),
            buffers: None,
        }
    }

    pub fn enter(&mut self, desc: &SceneDesc) {
        let spheres: Vec<_> = desc
            .meshes
            .iter()
            .map(|mesh| {
                let vertices = mesh.parts.iter().flat_map(|(_, part)| &part.vertices);
                let (center, radius) = bounding_sphere(vertices);
                Sphere { center, radius }
            })
            .collect();
        let bodies = desc.instances.iter();
        self.bodies = bodies
            .map(|instance| Body::new(spheres[instance.mesh.0], instance))
            .collect();
        self.lamps = desc.lamps.iter().map(shape).collect();
        self.restless = desc.instances.iter().any(|instance| {
            let quiet = matches!(instance.motion, Motion::Still | Motion::Guided);
            !quiet && instance.visibility.mask() & CASTERS != 0
        });
        self.moves.clear();
        self.maps.forget();
    }

    pub fn set_lamp(&mut self, index: usize, lamp: &Lamp) {
        if let Some(place) = self.lamps.get_mut(index) {
            *place = shape(lamp);
        }
    }

    pub fn place(&mut self, instance: usize, place: Option<Affine3A>) {
        let Some(body) = self.bodies.get_mut(instance).filter(|body| body.casts) else {
            return;
        };
        if body.place == place {
            return;
        }
        let old = std::mem::replace(&mut body.place, place);
        if self.moves.len() + 2 > MOVES {
            self.moves.clear();
            self.moves.push(EVERYWHERE);
            return;
        }
        let places = old.iter().chain(&place);
        self.moves.extend(places.map(|place| body.at(place)));
    }

    pub fn shift(&mut self, way: Vec3) {
        let places = self.bodies.iter_mut().filter_map(|body| body.place.as_mut());
        places.for_each(|place| place.translation -= thrust_core::math::Vec3A::from(way));
        let lamps = self.lamps.iter_mut().flatten();
        lamps.for_each(|lamp| lamp.position -= way);
        self.moves.clear();
        self.maps.forget();
    }

    pub fn forget(&mut self) {
        self.maps.forget();
    }

    pub fn aim(&mut self, gpu: &mut Gpu, data: &mut FrameData) -> Result<()> {
        let (work, atlas) = self.ensure(gpu)?;
        if data.reset != 0 {
            self.maps.forget();
        }
        let camera = Pyramid {
            eye: data.eye,
            forward: data.forward,
            right: data.right,
            up: data.up,
            tan: Vec2::new(data.tan_x, data.tan_y),
        };
        let lit = self.lamps.iter().enumerate();
        let lit = lit.filter_map(|(index, lamp)| Some((index, (*lamp)?)));
        self.maps.plan(lit, &camera, &self.moves, self.restless);
        self.moves.clear();
        for (view, draw) in self.head.views.iter_mut().zip(&self.maps.draws) {
            *view = draw.view;
        }
        self.head.view_count = self.maps.draws.len() as u32;
        self.head.maps = self.maps.records;
        data.interior.shadows = gpu.address(work)?;
        data.interior.lamp_atlas = atlas.slot();
        Ok(())
    }

    fn ensure(&mut self, gpu: &mut Gpu) -> Result<(BufferId, ImageId)> {
        if let Some(buffers) = self.buffers {
            return Ok(buffers);
        }
        let head = size_of::<LampHead>() as u64;
        let items = u64::from(LIMIT) * ITEM_BYTES * TILES as u64;
        let bytes = head + items + u64::from(CANDIDATES) * ITEM_BYTES;
        let work = gpu.create_buffer(bytes, BufferKind::Device)?;
        let atlas = gpu.create_image(ImageDesc {
            width: ATLAS[0],
            height: ATLAS[1],
            mips: 1,
            format: Format::Depth16,
        })?;
        let start = gpu.address(work)? + head;
        *self.head = LampHead {
            groups: [0, 1, 1, 0],
            draws: [[[ROW, 0, 1]; 2]; TILES],
            candidate_limit: CANDIDATES,
            limit: LIMIT,
            items: start,
            candidates: start + items,
            ..LampHead::zeroed()
        };
        self.buffers = Some((work, atlas));
        Ok((work, atlas))
    }

    pub fn head(&self) -> &[u8] {
        bytes_of(&*self.head)
    }

    pub fn tiles(&self) -> impl ExactSizeIterator<Item = ([u32; 4], [u64; 2])> {
        let first = std::mem::offset_of!(LampHead, draws);
        let step = size_of::<[u32; 3]>();
        self.maps.draws.iter().enumerate().map(move |(index, draw)| {
            let offset = |list: usize| (first + (index * 2 + list) * step) as u64;
            (draw.area, [offset(0), offset(1)])
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{Spot, Visibility};
    use thrust_scene::MeshId;

    #[test]
    fn dark_lamps_cast_no_shadows_and_cones_keep_their_width() {
        let lamp = Lamp {
            color: Vec3::ONE,
            spot: Some(Spot {
                direction: Vec3::X,
                up: Vec3::Y,
                inner: 0.2,
                outer: std::f32::consts::FRAC_PI_4,
                cookie: None,
            }),
            ..Lamp::default()
        };
        let made = shape(&lamp).unwrap();
        assert!((made.spread - 1.0).abs() < 1e-5 && made.up == Vec3::Y);
        let dark = Lamp {
            color: Vec3::ZERO,
            ..lamp
        };
        assert!(shape(&dark).is_none());
    }

    #[test]
    fn only_real_moves_of_casters_are_noticed() {
        let mut shadows = RoomShadows::new();
        let unit = Sphere {
            center: Vec3::X,
            radius: 1.0,
        };
        let instance = |visibility| Instance {
            mesh: MeshId(0),
            transform: Affine3A::IDENTITY,
            visibility,
            motion: Motion::Guided,
        };
        shadows.bodies = [Visibility::Solid, Visibility::Shadowless]
            .map(|visibility| Body::new(unit, &instance(visibility)))
            .into();
        let away = Affine3A::from_translation(Vec3::Y) * Affine3A::from_scale(Vec3::splat(3.0));
        shadows.place(0, Some(Affine3A::IDENTITY));
        shadows.place(1, Some(away));
        assert!(shadows.moves.is_empty());
        shadows.place(0, Some(away));
        let last = shadows.moves[1];
        assert_eq!((last.center, last.radius), (Vec3::new(3.0, 1.0, 0.0), 3.0));
        shadows.place(0, None);
        assert_eq!(shadows.moves.len(), 3);
    }
}
