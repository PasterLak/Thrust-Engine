use crate::AssetStore;
use crate::mesh::{Mesh, Vertex, encode_normal};
use crate::needles::draw_needles;
use crate::simplify::{simplify, thin_foliage};
use crate::texture::alpha_path;
use std::fs;
use std::path::Path;
use thrust_core::{Error, Result};

#[derive(Clone, Copy, Debug)]
pub enum Detail {
    Full,
    Simplified(f32),
    Tree { wood: f32, leaves: f32, growth: f32 },
    Conifer { wood: f32, needles: f32, growth: f32 },
}

#[derive(Clone, Debug)]
pub struct MaterialSource {
    pub name: String,
    pub albedo: Option<String>,
    pub normal: Option<String>,
    pub arm: Option<String>,
    pub cutout: bool,
    pub transparent: bool,
}

#[derive(Clone)]
pub struct ModelPart {
    pub node: usize,
    pub material: usize,
    pub mesh: Mesh,
}

pub struct Model {
    pub materials: Vec<MaterialSource>,
    pub parts: Vec<ModelPart>,
}

pub fn load_model(store: &AssetStore, source: &str, detail: Detail) -> Result<Model> {
    let bytes = store.cooked(source, &format!("{detail:?}"), |path| cook(path, detail))?;
    let folder = source.rsplit_once('/').map_or("", |(folder, _)| folder);
    decode(&bytes, folder).ok_or_else(|| Error::new("asset.model", format!("{source} is damaged")))
}

pub(crate) fn read_material(material: &gltf::Material<'_>, folder: &Path) -> MaterialSource {
    let file = |texture: gltf::Texture<'_>| match texture.source().source() {
        gltf::image::Source::Uri { uri, .. } => Some(uri.to_owned()),
        gltf::image::Source::View { .. } => None,
    };
    let surface = material.pbr_metallic_roughness();
    let name = material.name().unwrap_or("").to_owned();
    let albedo = surface.base_color_texture().and_then(|info| file(info.texture()));
    let transparent = name.ends_with("_glass");
    MaterialSource {
        cutout: material.alpha_mode() != gltf::material::AlphaMode::Opaque
            && !transparent
            && albedo
                .as_deref()
                .is_some_and(|uri| alpha_path(&folder.join(uri)).is_file()),
        transparent,
        normal: material.normal_texture().and_then(|info| file(info.texture())),
        arm: surface
            .metallic_roughness_texture()
            .and_then(|info| file(info.texture())),
        albedo,
        name,
    }
}

fn is_twig(material: &MaterialSource) -> bool {
    material.name.ends_with("twig") || material.name.ends_with("twigs")
}

fn cook(path: &Path, detail: Detail) -> Result<Vec<u8>> {
    let document = gltf::Gltf::open(path).map_err(Error::wrap("asset.gltf", path.display()))?;
    let folder = path.parent().unwrap_or(Path::new("."));
    let conifer = matches!(detail, Detail::Conifer { .. });
    let mut materials: Vec<_> = document
        .materials()
        .map(|material| read_material(&material, folder))
        .collect();
    for material in &mut materials {
        material.cutout &= !(conifer && is_twig(material));
    }
    let mut buffers = Vec::new();
    for buffer in document.buffers() {
        let gltf::buffer::Source::Uri(uri) = buffer.source() else {
            return Err(Error::new("asset.gltf", "embedded buffers are not supported"));
        };
        let file = folder.join(uri);
        buffers.push(fs::read(&file).map_err(Error::wrap("asset.missing", file.display()))?);
    }
    let mut output = Vec::new();
    encode_materials(&mut output, &materials);
    for node in document.nodes() {
        let Some(mesh) = node.mesh() else { continue };
        for primitive in mesh.primitives() {
            let material = primitive.material().index().unwrap_or(0);
            if materials
                .get(material)
                .is_some_and(|material| material.transparent)
            {
                continue;
            }
            let mesh = read_primitive(&primitive, &buffers, node.transform())?;
            let cutout = materials.get(material).is_some_and(|material| material.cutout);
            let twig = materials.get(material).is_some_and(is_twig);
            let mesh = match detail {
                Detail::Full => mesh,
                Detail::Simplified(ratio) => simplify(&mesh, ratio),
                Detail::Tree { leaves, growth, .. } if cutout => thin_foliage(&mesh, leaves, growth),
                Detail::Tree { wood, .. } => simplify(&mesh, wood),
                Detail::Conifer { needles, growth, .. } if twig => {
                    let alpha = materials[material]
                        .albedo
                        .as_deref()
                        .and_then(|uri| image::open(alpha_path(&folder.join(uri))).ok())
                        .map(|picture| picture.into_luma8());
                    draw_needles(&mesh, alpha.as_ref(), needles, growth)
                }
                Detail::Conifer { wood, .. } => simplify(&mesh, wood),
            };
            encode(
                &mut output,
                &ModelPart {
                    node: node.index(),
                    material,
                    mesh,
                },
            );
        }
    }
    Ok(output)
}

pub(crate) fn read_primitive(
    primitive: &gltf::Primitive<'_>,
    buffers: &[Vec<u8>],
    transform: gltf::scene::Transform,
) -> Result<Mesh> {
    let missing = |what: &str| Error::new("asset.gltf", format!("primitive has no {what}"));
    let reader = primitive.reader(|buffer| buffers.get(buffer.index()).map(Vec::as_slice));
    let positions = reader.read_positions().ok_or_else(|| missing("positions"))?;
    let normals = reader.read_normals().ok_or_else(|| missing("normals"))?;
    let uvs: Vec<[f32; 2]> = match reader.read_tex_coords(0) {
        Some(coordinates) => coordinates.into_f32().collect(),
        None => positions.clone().map(|[x, y, z]| [x + z, y]).collect(),
    };
    let indices = reader
        .read_indices()
        .ok_or_else(|| missing("indices"))?
        .into_u32()
        .collect();
    let [x, y, z, w] = transform.matrix();
    let place = |p: [f32; 3]| [0, 1, 2].map(|i| x[i] * p[0] + y[i] * p[1] + z[i] * p[2] + w[i]);
    let rotate = |n: [f32; 3]| [0, 1, 2].map(|i| x[i] * n[0] + y[i] * n[1] + z[i] * n[2]);
    let mapped = primitive
        .material()
        .pbr_metallic_roughness()
        .base_color_texture()
        .and_then(|info| info.texture_transform())
        .map_or(([0.0; 2], 0.0, [1.0; 2]), |change| {
            (change.offset(), change.rotation(), change.scale())
        });
    let vertices = positions
        .zip(normals)
        .zip(uvs)
        .map(|((position, normal), uv)| Vertex {
            position: place(position),
            normal: encode_normal(rotate(normal)),
            uv: map_texture(uv, mapped),
        })
        .collect();
    Ok(Mesh { vertices, indices })
}

fn map_texture(uv: [f32; 2], (offset, rotation, scale): ([f32; 2], f32, [f32; 2])) -> [f32; 2] {
    let (sin, cos) = rotation.sin_cos();
    let [u, v] = [uv[0] * scale[0], uv[1] * scale[1]];
    [offset[0] + cos * u + sin * v, offset[1] - sin * u + cos * v]
}

fn encode_text(output: &mut Vec<u8>, text: &str) {
    output.extend_from_slice(&(text.len() as u32).to_le_bytes());
    output.extend_from_slice(text.as_bytes());
}

fn encode_materials(output: &mut Vec<u8>, materials: &[MaterialSource]) {
    output.extend_from_slice(&(materials.len() as u32).to_le_bytes());
    for material in materials {
        let flags = u32::from(material.cutout) | u32::from(material.transparent) << 1;
        output.extend_from_slice(&flags.to_le_bytes());
        encode_text(output, &material.name);
        for path in [&material.albedo, &material.normal, &material.arm] {
            encode_text(output, path.as_deref().unwrap_or(""));
        }
    }
}

fn encode(output: &mut Vec<u8>, part: &ModelPart) {
    let header = [
        part.node,
        part.material,
        part.mesh.vertices.len(),
        part.mesh.indices.len(),
    ]
    .map(|value| value as u32);
    output.extend_from_slice(bytemuck::cast_slice(&header));
    output.extend_from_slice(bytemuck::cast_slice(&part.mesh.vertices));
    output.extend_from_slice(bytemuck::cast_slice(&part.mesh.indices));
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, size: usize) -> Option<&'a [u8]> {
        let (head, tail) = self.0.split_at_checked(size)?;
        self.0 = tail;
        Some(head)
    }

    fn number(&mut self) -> Option<usize> {
        Some(u32::from_le_bytes(*self.take(4)?.first_chunk()?) as usize)
    }

    fn text(&mut self) -> Option<&'a str> {
        let length = self.number()?;
        std::str::from_utf8(self.take(length)?).ok()
    }
}

fn decode(bytes: &[u8], folder: &str) -> Option<Model> {
    let mut reader = Reader(bytes);
    let mut materials = Vec::new();
    for _ in 0..reader.number()? {
        let flags = reader.number()?;
        let name = reader.text()?.to_owned();
        let mut path = || {
            let uri = reader.text()?;
            Some((!uri.is_empty()).then(|| format!("{folder}/{uri}")))
        };
        let (albedo, normal, arm) = (path()?, path()?, path()?);
        materials.push(MaterialSource {
            name,
            albedo,
            normal,
            arm,
            cutout: flags & 1 != 0,
            transparent: flags & 2 != 0,
        });
    }
    let mut parts = Vec::new();
    while !reader.0.is_empty() {
        let (node, material) = (reader.number()?, reader.number()?);
        let (vertices, indices) = (reader.number()?, reader.number()?);
        let vertices = bytemuck::pod_collect_to_vec(reader.take(vertices.checked_mul(size_of::<Vertex>())?)?);
        let indices = bytemuck::pod_collect_to_vec(reader.take(indices.checked_mul(4)?)?);
        parts.push(ModelPart {
            node,
            material,
            mesh: Mesh { vertices, indices },
        });
    }
    Some(Model { materials, parts })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoded_model_round_trips_and_truncation_fails() {
        let mut mesh = Mesh::default();
        mesh.quad([[0.0; 3]; 4], [[0.5; 2]; 4], [0.0, 1.0, 0.0]);
        let material = MaterialSource {
            name: "leaf".into(),
            albedo: Some("leaf.jpg".into()),
            normal: None,
            arm: None,
            cutout: true,
            transparent: false,
        };
        let mut bytes = Vec::new();
        encode_materials(&mut bytes, &[material]);
        encode(
            &mut bytes,
            &ModelPart {
                node: 3,
                material: 0,
                mesh: mesh.clone(),
            },
        );
        let model = decode(&bytes, "models/a").unwrap();
        assert_eq!(model.materials[0].albedo.as_deref(), Some("models/a/leaf.jpg"));
        assert!(model.materials[0].cutout && model.materials[0].normal.is_none());
        assert_eq!(
            (model.parts[0].node, &model.parts[0].mesh.vertices),
            (3, &mesh.vertices)
        );
        assert!(decode(&bytes[..bytes.len() - 4], "").is_none());
    }
}
