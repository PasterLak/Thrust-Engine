use thrust_asset::Mesh;
use thrust_core::math::{Affine3A, Vec2, Vec3, Vec3Swizzles};
use thrust_scene::{Material, MaterialFlags, Motion, SceneDesc, Visibility};

const CELL: f32 = 0.75;
const MOST_CELLS: f32 = 1024.0;
const LARGEST: f32 = 60.0;
const HEADROOM: f32 = 1.8;
const STEEP: f32 = 0.3;
const EDGE: f32 = 2.0;
const OPEN: f32 = f32::NEG_INFINITY;
const LEAST_SHARE: f32 = 0.2;

#[derive(Clone, Copy)]
struct Column {
    lowest: f32,
    roof: f32,
    share: f32,
}

const EMPTY: Column = Column {
    lowest: f32::INFINITY,
    roof: OPEN,
    share: 0.0,
};

#[derive(Default)]
pub(crate) struct Shelter {
    origin: Vec2,
    size: [usize; 2],
    low: f32,
    step: f32,
    columns: Vec<Column>,
}

struct Slab {
    corners: [Vec3; 3],
}

fn covers(material: &Material) -> bool {
    let airy = [
        MaterialFlags::FOLIAGE,
        MaterialFlags::GRASS,
        MaterialFlags::NEEDLES,
        MaterialFlags::TERRAIN,
        MaterialFlags::SEA,
        MaterialFlags::GLASS,
        MaterialFlags::WINDOW,
    ];
    !material.cutout && !airy.into_iter().any(|flag| material.flags.contains(flag))
}

fn slabs<'a>(mesh: &'a Mesh, place: &'a Affine3A) -> impl Iterator<Item = Slab> + 'a {
    let corner = |index: u32| place.transform_point3(mesh.vertices[index as usize].position.into());
    let (corners, _) = mesh.indices.as_chunks::<3>();
    corners.iter().filter_map(move |indices| {
        let corners = indices.map(corner);
        let [a, b, c] = corners;
        let normal = (b - a).cross(c - a);
        (normal.y.abs() > STEEP * normal.length()).then_some(Slab { corners })
    })
}

impl Slab {
    fn share(&self) -> f32 {
        let [a, b, c] = self.corners.map(|corner| corner.xz() / CELL);
        ((b - a).perp_dot(c - a).abs() * 0.5).min(1.0)
    }

    fn height(&self, spot: Vec2) -> f32 {
        let [a, b, c] = self.corners;
        let normal = (b - a).cross(c - a);
        let away = spot - a.xz();
        let height = a.y - (normal.x * away.x + normal.z * away.y) / normal.y;
        height.clamp(a.y.min(b.y).min(c.y), a.y.max(b.y).max(c.y))
    }

    fn touches(&self, middle: Vec2, half: f32) -> bool {
        let corners = self.corners.map(|corner| corner.xz() - middle);
        (0..3).all(|index| {
            let edge = corners[(index + 1) % 3] - corners[index];
            let axis = Vec2::new(-edge.y, edge.x);
            let reach = half * (axis.x.abs() + axis.y.abs());
            let [a, b, c] = corners.map(|corner| corner.dot(axis));
            a.min(b).min(c) <= reach && a.max(b).max(c) >= -reach
        })
    }
}

fn spline(part: f32) -> [f32; 3] {
    let part = part - 0.5;
    [
        0.5 * (0.5 - part) * (0.5 - part),
        0.75 - part * part,
        0.5 * (0.5 + part) * (0.5 + part),
    ]
}

fn ramp(from: f32, to: f32, value: f32) -> f32 {
    let part = ((value - from) / (to - from)).clamp(0.0, 1.0);
    part * part * (3.0 - 2.0 * part)
}

impl Shelter {
    pub fn new(desc: &SceneDesc) -> Self {
        let solid = |material: &usize| desc.materials.get(*material).is_some_and(covers);
        let reach = |mesh: &thrust_scene::SceneMesh| {
            let parts = mesh.parts.iter().filter(|(material, _)| solid(material));
            let vertices = parts.flat_map(|(_, part)| &part.vertices);
            vertices
                .map(|vertex| Vec3::from(vertex.position).length())
                .fold(0.0, f32::max)
        };
        let reaches: Vec<f32> = desc.meshes.iter().map(reach).collect();
        let still = || {
            desc.instances.iter().filter(|instance| {
                let reach = reaches.get(instance.mesh).copied().unwrap_or(0.0);
                let [x, y, z] = [0, 1, 2].map(|axis| instance.transform.matrix3.col(axis).length());
                let reach = reach * x.max(y).max(z);
                instance.motion == Motion::Still
                    && instance.visibility == Visibility::Solid
                    && reach > 0.0
                    && reach < LARGEST
            })
        };
        let every = |visit: &mut dyn FnMut(&Slab)| {
            for instance in still() {
                let parts = desc.meshes[instance.mesh].parts.iter();
                for (_, part) in parts.filter(|(material, _)| solid(material)) {
                    slabs(part, &instance.transform).for_each(|slab| visit(&slab));
                }
            }
        };
        let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
        every(&mut |slab| {
            for corner in slab.corners {
                low = low.min(corner);
                high = high.max(corner);
            }
        });
        let extent = high - low;
        let widest = extent.x.max(extent.z) + EDGE * 2.0 * CELL;
        if !widest.is_finite() || extent.y < HEADROOM || widest > MOST_CELLS * CELL {
            return Self::default();
        }
        let origin = low.xz() - EDGE * CELL;
        let size = [extent.x, extent.z].map(|side| (side / CELL + EDGE * 2.0).ceil() as usize);
        let mut columns = vec![EMPTY; size[0] * size[1]];
        let fill = |columns: &mut [Column], change: fn(&mut Column, f32, f32)| {
            every(&mut |slab| {
                let [a, b, c] = slab.corners.map(|corner| (corner.xz() - origin) / CELL);
                let (from, to) = (a.min(b).min(c), a.max(b).max(c));
                for z in from.y as usize..=(to.y as usize).min(size[1] - 1) {
                    for x in from.x as usize..=(to.x as usize).min(size[0] - 1) {
                        let middle = origin + (Vec2::new(x as f32, z as f32) + 0.5) * CELL;
                        if slab.touches(middle, CELL * 0.499) {
                            change(&mut columns[z * size[0] + x], slab.height(middle), slab.share());
                        }
                    }
                }
            });
        };
        fill(&mut columns, |column, height, _| {
            column.lowest = column.lowest.min(height)
        });
        for column in &mut columns {
            if column.lowest > low.y + HEADROOM {
                column.lowest = low.y;
            }
        }
        fill(&mut columns, |column, height, share| {
            if height > column.lowest + HEADROOM {
                column.roof = column.roof.max(height);
                column.share += share;
            }
        });
        for column in &mut columns {
            if column.share < LEAST_SHARE {
                column.roof = OPEN;
            }
        }
        Self {
            origin,
            size,
            low: low.y,
            step: extent.y / 65534.0,
            columns,
        }
    }

    pub fn shift(&mut self, way: Vec3) {
        self.origin -= way.xz();
        self.low -= way.y;
        for column in &mut self.columns {
            column.lowest -= way.y;
            column.roof -= way.y;
        }
    }

    pub fn openness(&self, point: Vec3) -> f32 {
        if self.columns.is_empty() {
            return 1.0;
        }
        let spot = (point.xz() - self.origin) / CELL;
        let (across, along) = (spline(spot.x - spot.x.floor()), spline(spot.y - spot.y.floor()));
        let mut covered = 0.0;
        for (z, along) in along.into_iter().enumerate() {
            for (x, across) in across.into_iter().enumerate() {
                let cell = spot.floor() + Vec2::new(x as f32 - 1.0, z as f32 - 1.0);
                if cell.min_element() < 0.0 || cell.x >= self.size[0] as f32 || cell.y >= self.size[1] as f32
                {
                    continue;
                }
                let column = &self.columns[cell.y as usize * self.size[0] + cell.x as usize];
                covered += across * along * ramp(-0.1, 0.0, column.roof - point.y);
            }
        }
        (1.0 - covered * 2.0).max(0.0)
    }

    pub fn size(&self) -> [u32; 2] {
        self.size.map(|side| side.max(1) as u32)
    }

    pub fn pixels(&self) -> Vec<u8> {
        if self.columns.is_empty() {
            return vec![0; 4];
        }
        let code = |height: f32| (((height - self.low) / self.step) as u16).saturating_add(1);
        let texel = |column: &Column| {
            if column.roof == OPEN {
                return [0; 4];
            }
            let [low, high] = code(column.roof).to_le_bytes();
            [low, high, 0, 0]
        };
        self.columns.iter().flat_map(texel).collect()
    }

    pub fn place(&self) -> [[f32; 4]; 2] {
        let [width, height] = self.size.map(|side| side as f32);
        [
            [self.origin.x, self.origin.y, 1.0 / CELL, self.low - self.step],
            [self.step, width, height, 0.0],
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use thrust_core::math::vec3;
    use thrust_scene::{Instance, SceneMesh};

    fn slab(size: f32) -> SceneMesh {
        let mut mesh = Mesh::default();
        let half = size * 0.5;
        mesh.quad(
            [
                [-half, 0.0, -half],
                [half, 0.0, -half],
                [half, 0.0, half],
                [-half, 0.0, half],
            ],
            [[0.0; 2]; 4],
            [0.0, 1.0, 0.0],
        );
        SceneMesh {
            parts: vec![(0, mesh)],
            flexible: false,
        }
    }

    fn scene(flags: MaterialFlags) -> SceneDesc {
        let place = |mesh, height| Instance {
            mesh,
            transform: Affine3A::from_translation(vec3(5.0, height, -3.0)),
            visibility: Visibility::Solid,
            motion: Motion::Still,
        };
        SceneDesc {
            materials: vec![Material {
                flags,
                ..Material::default()
            }],
            meshes: vec![slab(20.0), slab(8.0), slab(1.0)],
            instances: vec![
                place(0, 0.0),
                place(1, 3.0),
                place(1, 3.2),
                place(2, 0.8),
                place(2, 2.1),
            ],
            ..SceneDesc::default()
        }
    }

    #[test]
    fn a_roof_covers_what_is_below_it() {
        let shelter = Shelter::new(&scene(MaterialFlags::NONE));
        let open = |x: f32, y: f32| shelter.openness(vec3(5.0 + x, y, -3.0));
        assert!(open(0.0, 0.0) < 0.01 && open(0.0, 2.9) < 0.01);
        assert!(open(0.0, 3.4) > 0.99, "{}", open(0.0, 3.4));
        assert!(open(7.0, 0.0) > 0.99 && open(100.0, 0.0) > 0.99);
        let edge: Vec<f32> = (0..20).map(|step| open(4.0 + step as f32 * 0.1, 0.0)).collect();
        assert!(edge.is_sorted() && edge.iter().any(|open| (0.2..0.8).contains(open)));
        assert_eq!(shelter.pixels().len(), shelter.columns.len() * 4);
    }

    #[test]
    fn leaves_and_glass_are_no_roof() {
        let shelter = Shelter::new(&scene(MaterialFlags::GLASS));
        assert_eq!(shelter.openness(vec3(5.0, 0.0, -3.0)), 1.0);
        assert_eq!(shelter.pixels().len(), 4);
    }
}
