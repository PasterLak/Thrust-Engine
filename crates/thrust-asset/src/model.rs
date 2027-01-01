use crate::AssetStore;
use crate::attached::{buffer_bytes, local_path, picture_name};
use crate::mesh::{Mesh, Vertex, encode_normal};
use crate::needles::draw_needles;
use crate::scene_file::open_gltf;
use crate::simplify::{simplify, simplify_smooth, thin_foliage};
use crate::texture::{alpha_path, has_holes};
use std::path::Path;
use thrust_core::math::{Mat3, Mat4, Vec3};
use thrust_core::{Error, Result};

const COOK: &str = "placed 2";

#[derive(Clone, Copy, Debug)]
pub enum Detail {
    Full,
    Simplified(f32),
    Smooth(f32),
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
    pub color: [f32; 3],
    pub roughness: f32,
    pub metal: f32,
    pub emissive: [f32; 3],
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
    let bytes = store.cooked(source, &format!("{detail:?} {COOK}"), |path| cook(path, detail))?;
    let folder = source.rsplit_once('/').map_or("", |(folder, _)| folder);
    decode(&bytes, folder).ok_or_else(|| Error::new("asset.model", format!("{source} is damaged")))
}

pub(crate) fn read_material(material: &gltf::Material<'_>, file: &str) -> MaterialSource {
    let path = |texture: gltf::Texture<'_>| {
        let picture = texture.source();
        match picture.source() {
            gltf::image::Source::Uri { uri, .. } if !uri.starts_with("data:") => local_path(uri),
            _ => picture_name(file, picture.index()),
        }
    };
    let surface = material.pbr_metallic_roughness();
    let name = material.name().unwrap_or("").to_owned();
    let [red, green, blue, _] = surface.base_color_factor();
    let glow = match material.emissive_texture() {
        Some(_) => 0.0,
        None => material.emissive_strength().unwrap_or(1.0),
    };
    MaterialSource {
        cutout: false,
        transparent: name.ends_with("_glass"),
        albedo: surface.base_color_texture().map(|info| path(info.texture())),
        normal: material.normal_texture().map(|info| path(info.texture())),
        arm: surface
            .metallic_roughness_texture()
            .map(|info| path(info.texture())),
        color: [red, green, blue],
        roughness: surface.roughness_factor(),
        metal: surface.metallic_factor(),
        emissive: material.emissive_factor().map(|part| part * glow),
        name,
    }
}

pub(crate) fn is_cutout(material: &gltf::Material<'_>, found: &MaterialSource, folder: &Path) -> bool {
    let albedo = found.albedo.as_ref().filter(|_| !found.transparent);
    albedo.is_some_and(|albedo| has_holes(&folder.join(albedo), material.alpha_mode()))
}

pub(crate) fn file_name(path: &Path) -> &str {
    path.file_name().and_then(|name| name.to_str()).unwrap_or("")
}

fn is_twig(material: &MaterialSource) -> bool {
    material.name.ends_with("twig") || material.name.ends_with("twigs")
}

fn cook(path: &Path, detail: Detail) -> Result<Vec<u8>> {
    let document = open_gltf(path)?;
    let folder = path.parent().unwrap_or(Path::new("."));
    let conifer = matches!(detail, Detail::Conifer { .. });
    let mut materials: Vec<_> = document
        .materials()
        .map(|material| {
            let mut found = read_material(&material, file_name(path));
            found.cutout = is_cutout(&material, &found, folder);
            found
        })
        .collect();
    for material in &mut materials {
        material.cutout &= !(conifer && is_twig(material));
    }
    let mut buffers = Vec::new();
    for buffer in document.buffers() {
        let uri = match buffer.source() {
            gltf::buffer::Source::Uri(uri) => Some(uri),
            gltf::buffer::Source::Bin => None,
        };
        buffers.push(buffer_bytes(uri, document.blob.as_deref(), folder)?);
    }
    let mut output = Vec::new();
    encode_materials(&mut output, &materials);
    let places = places(&document);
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
            let mesh = read_primitive(&primitive, &buffers, places[node.index()])?;
            let cutout = materials.get(material).is_some_and(|material| material.cutout);
            let twig = materials.get(material).is_some_and(is_twig);
            let mesh = match detail {
                Detail::Full => mesh,
                Detail::Simplified(ratio) => simplify(&mesh, ratio),
                Detail::Smooth(ratio) => simplify_smooth(&mesh, ratio),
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
    place: Mat4,
) -> Result<Mesh> {
    let missing = |what: &str| Error::new("asset.gltf", format!("primitive has no {what}"));
    if primitive.mode() != gltf::mesh::Mode::Triangles {
        let text = format!("{:?} are not supported, only triangles", primitive.mode());
        return Err(Error::new("asset.gltf", text));
    }
    let reader = primitive.reader(|buffer| buffers.get(buffer.index()).map(Vec::as_slice));
    let positions = reader.read_positions().ok_or_else(|| missing("positions"))?;
    let count = positions.len();
    let mut indices: Vec<u32> = match reader.read_indices() {
        Some(indices) => indices.into_u32().collect(),
        None => (0..count as u32).collect(),
    };
    let normals = match reader.read_normals() {
        Some(normals) => normals.collect(),
        None => smooth_normals(&positions.clone().collect::<Vec<_>>(), &indices),
    };
    if normals.len() != count {
        let text = format!("{count} positions have {} normals", normals.len());
        return Err(Error::new("asset.gltf", text));
    }
    let uvs: Vec<[f32; 2]> = match reader.read_tex_coords(0) {
        Some(coordinates) => coordinates.into_f32().collect(),
        None => positions.clone().map(|[x, y, z]| [x + z, y]).collect(),
    };
    if uvs.len() != count {
        let text = format!("{count} positions have {} texture coordinates", uvs.len());
        return Err(Error::new("asset.gltf", text));
    }
    let [x, y, z] = Mat3::from_mat4(place).to_cols_array_2d().map(Vec3::from);
    let side = if x.cross(y).dot(z) < 0.0 { -1.0 } else { 1.0 };
    let turn = Mat3::from_cols(y.cross(z), z.cross(x), x.cross(y)) * side;
    if side < 0.0 {
        indices
            .as_chunks_mut::<3>()
            .0
            .iter_mut()
            .for_each(|triangle| triangle.swap(1, 2));
    }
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
            position: place.transform_point3(position.into()).to_array(),
            normal: encode_normal((turn * Vec3::from(normal)).to_array()),
            uv: map_texture(uv, mapped),
        })
        .collect();
    let mesh = Mesh { vertices, indices };
    mesh.check()?;
    Ok(mesh)
}

fn smooth_normals(points: &[[f32; 3]], indices: &[u32]) -> Vec<[f32; 3]> {
    let mut sums = vec![Vec3::ZERO; points.len()];
    for triangle in indices.as_chunks::<3>().0 {
        let [Some(a), Some(b), Some(c)] = triangle.map(|index| points.get(index as usize)) else {
            continue;
        };
        let [a, b, c] = [a, b, c].map(|point| Vec3::from(*point));
        let wide = (b - a).cross(c - a);
        for index in triangle {
            sums[*index as usize] += wide;
        }
    }
    sums.into_iter()
        .map(|sum| sum.normalize_or(Vec3::Y).to_array())
        .collect()
}

fn map_texture(uv: [f32; 2], (offset, rotation, scale): ([f32; 2], f32, [f32; 2])) -> [f32; 2] {
    let (sin, cos) = rotation.sin_cos();
    let [u, v] = [uv[0] * scale[0], uv[1] * scale[1]];
    [offset[0] + cos * u + sin * v, offset[1] - sin * u + cos * v]
}

pub(crate) fn beside(folder: &str, file: &str) -> String {
    if folder.is_empty() {
        file.to_owned()
    } else {
        format!("{folder}/{file}")
    }
}

fn places(document: &gltf::Document) -> Vec<Mat4> {
    let local = |node: gltf::Node<'_>| Mat4::from_cols_array_2d(&node.transform().matrix());
    let mut places: Vec<_> = document.nodes().map(local).collect();
    let mut parents = vec![None; places.len()];
    for node in document.nodes() {
        for child in node.children() {
            parents[child.index()] = Some(node.index());
        }
    }
    let own = places.clone();
    for (node, place) in places.iter_mut().enumerate() {
        let above = std::iter::successors(parents[node], |parent| parents[*parent]);
        for parent in above.take(own.len()) {
            *place = own[parent] * *place;
        }
    }
    places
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
        let [[red, green, blue], glow] = [material.color, material.emissive];
        let looks = [
            red,
            green,
            blue,
            material.roughness,
            material.metal,
            glow[0],
            glow[1],
            glow[2],
        ];
        output.extend_from_slice(bytemuck::cast_slice(&looks));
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
            Some((!uri.is_empty()).then(|| beside(folder, uri)))
        };
        let (albedo, normal, arm) = (path()?, path()?, path()?);
        let mut looks = [0.0; 8];
        bytemuck::cast_slice_mut(&mut looks).copy_from_slice(reader.take(size_of::<[f32; 8]>())?);
        let [red, green, blue, roughness, metal, glow @ ..] = looks;
        materials.push(MaterialSource {
            name,
            albedo,
            normal,
            arm,
            cutout: flags & 1 != 0,
            transparent: flags & 2 != 0,
            color: [red, green, blue],
            roughness,
            metal,
            emissive: glow,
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
    use std::fs;

    #[test]
    fn nested_stretched_and_mirrored_nodes_are_placed() {
        let root = std::env::temp_dir().join(format!("thrust-nested-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let slope = Vec3::new(1.0, 1.0, 0.0).normalize();
        let points = [Vec3::ZERO, Vec3::new(-1.0, 1.0, 0.0), Vec3::Z];
        let mut bytes: Vec<u8> = bytemuck::cast_slice(&points.map(|point| point.to_array())).to_vec();
        bytes.extend_from_slice(bytemuck::cast_slice(&[slope.to_array(); 3]));
        bytes.extend_from_slice(bytemuck::cast_slice(&[0u32, 1, 2]));
        fs::write(root.join("a.bin"), &bytes).unwrap();
        let text = r#"{"asset":{"version":"2.0"},"buffers":[{"uri":"a.bin","byteLength":84}],
            "bufferViews":[{"buffer":0,"byteLength":36},{"buffer":0,"byteOffset":36,"byteLength":36},
            {"buffer":0,"byteOffset":72,"byteLength":12}],
            "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3",
            "min":[-1,0,0],"max":[0,1,1]},
            {"bufferView":1,"componentType":5126,"count":3,"type":"VEC3"},
            {"bufferView":2,"componentType":5125,"count":3,"type":"SCALAR"}],
            "materials":[{"pbrMetallicRoughness":{"baseColorTexture":{"index":0}}}],
            "textures":[{"source":0}],"images":[{"uri":"leaf.jpg"}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":0,"NORMAL":1},"indices":2,"material":0}]}],
            "nodes":[{"mesh":0,"scale":[-3,1,1]},{"children":[0],"translation":[5,0,0]}],
            "scenes":[{"nodes":[1]}],"scene":0}"#;
        fs::write(root.join("a.gltf"), text).unwrap();
        let store = AssetStore::folder(&root, &root.join("cache"));
        let model = load_model(&store, "a.gltf", Detail::Full);
        fs::remove_dir_all(&root).unwrap();
        let model = model.unwrap();
        assert_eq!(model.materials[0].albedo.as_deref(), Some("leaf.jpg"));
        let mesh = &model.parts[0].mesh;
        let corners: Vec<_> = mesh
            .vertices
            .iter()
            .map(|vertex| Vec3::from(vertex.position))
            .collect();
        assert_eq!(
            corners,
            [Vec3::X * 5.0, Vec3::new(8.0, 1.0, 0.0), Vec3::new(5.0, 0.0, 1.0)]
        );
        let [a, b, c] = [0, 1, 2].map(|corner| corners[mesh.indices[corner] as usize]);
        let face = (b - a).cross(c - a).normalize();
        let normal = Vec3::from(crate::mesh::decode_normal(mesh.vertices[0].normal));
        assert!(face.dot(normal) > 0.999, "{face} {normal}");
    }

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
            color: [0.5, 0.25, 1.0],
            roughness: 0.3,
            metal: 0.7,
            emissive: [0.0, 2.0, 0.0],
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
        let found = &model.materials[0];
        assert_eq!((found.color, found.emissive), ([0.5, 0.25, 1.0], [0.0, 2.0, 0.0]));
        assert_eq!((found.roughness, found.metal), (0.3, 0.7));
        assert!(model.materials[0].cutout && model.materials[0].normal.is_none());
        assert_eq!(
            (model.parts[0].node, &model.parts[0].mesh.vertices),
            (3, &mesh.vertices)
        );
        assert!(decode(&bytes[..bytes.len() - 4], "").is_none());
        thrust_counting::harm(&bytes, 20_000, 1 << 24, |bytes| {
            let _ = decode(bytes, "");
        });
    }

    fn triangle(name: &str, [positions, normals]: [usize; 2], indices: &[u32]) -> Result<Model> {
        let root = std::env::temp_dir().join(format!("thrust-{name}-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let mut bytes = vec![0; (positions + normals) * 12];
        bytes.extend_from_slice(bytemuck::cast_slice(indices));
        fs::write(root.join("a.bin"), &bytes).unwrap();
        let (first, second) = (positions * 12, normals * 12);
        let (third, whole, count) = (indices.len() * 4, bytes.len(), indices.len());
        let text = format!(
            r#"{{"asset":{{"version":"2.0"}},"buffers":[{{"uri":"a.bin","byteLength":{whole}}}],
            "bufferViews":[{{"buffer":0,"byteLength":{first}}},
            {{"buffer":0,"byteOffset":{first},"byteLength":{second}}},
            {{"buffer":0,"byteOffset":{},"byteLength":{third}}}],
            "accessors":[{{"bufferView":0,"componentType":5126,"count":{positions},"type":"VEC3",
            "min":[0,0,0],"max":[0,0,0]}},
            {{"bufferView":1,"componentType":5126,"count":{normals},"type":"VEC3"}},
            {{"bufferView":2,"componentType":5125,"count":{count},"type":"SCALAR"}}],
            "meshes":[{{"primitives":[{{"attributes":{{"POSITION":0,"NORMAL":1}},"indices":2}}]}}],
            "nodes":[{{"mesh":0}}]}}"#,
            first + second
        );
        fs::write(root.join("a.gltf"), text).unwrap();
        let store = AssetStore::folder(&root, &root.join("cache"));
        let model = load_model(&store, "a.gltf", Detail::Simplified(0.5));
        fs::remove_dir_all(&root).unwrap();
        model
    }

    #[test]
    fn a_broken_primitive_is_an_error_that_says_what_is_wrong() {
        assert!(triangle("sound", [3, 3], &[0, 1, 2]).is_ok());
        for (name, counts, indices, text) in [
            (
                "beyond",
                [3, 3],
                &[0, 1, 3][..],
                "index 3 is beyond the 3 vertices",
            ),
            (
                "part",
                [3, 3],
                &[0, 1, 2, 0],
                "4 indices do not make whole triangles",
            ),
            ("few", [3, 2], &[0, 1, 2], "3 positions have 2 normals"),
        ] {
            let error = triangle(name, counts, indices).err().unwrap();
            assert_eq!(error.message, text);
        }
    }

    #[test]
    fn broken_meshes_never_reach_native_code() {
        let mesh = Mesh {
            vertices: vec![Vertex::default(); 3],
            indices: (0..600).collect(),
        };
        assert_eq!(crate::simplify_surface(&mesh, 0.1).indices, mesh.indices);
        assert!(crate::build_clusters(&mesh).is_none());
        let mut clusters = crate::Clusters::default();
        crate::add_coarse(&mesh, &mut clusters, None);
        assert!(clusters.clusters.is_empty());
        #[cfg(not(target_family = "wasm"))]
        assert_eq!(crate::carve(mesh).unwrap_err().code, "asset.mesh");
    }
}
