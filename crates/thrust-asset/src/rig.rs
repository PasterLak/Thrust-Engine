use crate::AssetStore;
use crate::attached::{buffer_bytes, picture_uri};
use crate::material::{MaterialSource, is_cutout, read_material};
use crate::mesh::Mesh;
use crate::model::{beside, file_name, read_primitive};
use crate::scene_file::{open_gltf, read_gltf};
use bytemuck::{Pod, Zeroable};
use gltf::animation::util::ReadOutputs;
use std::borrow::Cow;
use std::path::Path;
use thrust_core::math::{Affine3A, Mat4, Quat, Vec3};
use thrust_core::{Error, Result};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Local {
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Local {
    pub const IDENTITY: Self = Self {
        position: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };

    pub fn matrix(&self) -> Affine3A {
        Affine3A::from_scale_rotation_translation(self.scale, self.rotation, self.position)
    }
}

#[derive(Clone, Debug)]
pub struct Joint {
    pub name: String,
    pub parent: Option<usize>,
    pub rest: Local,
}

#[derive(Clone, Copy, Debug)]
pub struct Bind {
    pub joint: usize,
    pub inverse: Affine3A,
}

#[derive(Clone, Debug, Default)]
pub struct Skeleton {
    pub joints: Vec<Joint>,
    pub binds: Vec<Bind>,
    pub morphs: Vec<f32>,
}

#[derive(Clone, Copy, Pod, Zeroable, Debug, PartialEq)]
#[repr(C)]
pub struct Influence {
    pub binds: [u16; 4],
    pub weights: [u16; 4],
}

#[derive(Clone, Copy, Pod, Zeroable, Debug, PartialEq)]
#[repr(C)]
pub struct MorphDelta {
    pub position: [f32; 3],
    pub normal: u32,
}

#[derive(Clone)]
pub struct RigPart {
    pub material: usize,
    pub mesh: Mesh,
    pub influences: Vec<Influence>,
    pub first_morph: usize,
    pub morphs: Vec<Vec<MorphDelta>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interpolation {
    Step,
    Linear,
    Cubic,
}

#[derive(Clone, Debug)]
pub enum Channel {
    Position(Vec<Vec3>),
    Rotation(Vec<Quat>),
    Scale(Vec<Vec3>),
    Morphs {
        first: usize,
        count: usize,
        values: Vec<f32>,
    },
}

#[derive(Clone, Debug)]
pub struct Track {
    pub joint: usize,
    pub times: Vec<f32>,
    pub interpolation: Interpolation,
    pub channel: Channel,
}

#[derive(Clone, Debug)]
pub struct Clip {
    pub name: String,
    pub duration: f32,
    pub tracks: Vec<Track>,
}

pub struct Rig {
    pub materials: Vec<MaterialSource>,
    pub parts: Vec<RigPart>,
    pub skeleton: Skeleton,
    pub clips: Vec<Clip>,
}

pub fn load_rig(store: &AssetStore, source: &str) -> Result<Rig> {
    let bytes = store.cooked(source, "rig 2", cook)?;
    let (folder, file) = source.rsplit_once('/').unwrap_or(("", source));
    rig_of(&bytes, folder, file)
}

fn damaged(what: &str) -> Error {
    Error::new("asset.rig", what.to_owned())
}

fn cook(path: &Path) -> Result<Vec<u8>> {
    let document = open_gltf(path)?;
    let folder = path.parent().unwrap_or(Path::new("."));
    let mut root = document.document.clone().into_json();
    for material in document.materials() {
        let found = read_material(&material, file_name(path));
        if let Some(index) = material.index()
            && !found.transparent
            && !is_cutout(&material, &found, folder)
        {
            root.materials[index].alpha_mode =
                gltf::json::validation::Checked::Valid(gltf::material::AlphaMode::Opaque);
        }
    }
    let mut data = Vec::new();
    let mut starts = Vec::new();
    for buffer in document.buffers() {
        data.resize(data.len().next_multiple_of(16), 0);
        starts.push(data.len());
        let uri = match buffer.source() {
            gltf::buffer::Source::Uri(uri) => Some(uri),
            gltf::buffer::Source::Bin => None,
        };
        let source = buffer_bytes(uri, document.blob.as_deref(), folder)?;
        data.extend_from_slice(&source);
    }
    for view in &mut root.buffer_views {
        let start = starts
            .get(view.buffer.value())
            .ok_or_else(|| damaged("a view has no buffer"))?;
        let offset = view.byte_offset.map_or(0, |offset| offset.0) + *start as u64;
        view.byte_offset = Some(offset.into());
        view.buffer = gltf::json::Index::new(0);
    }
    for (index, picture) in root.images.iter_mut().enumerate() {
        let within = picture.uri.as_ref().is_none_or(|uri| uri.starts_with("data:"));
        if within {
            picture.uri = Some(picture_uri(file_name(path), index));
            picture.buffer_view = None;
        }
    }
    root.buffers.truncate(1);
    if let Some(buffer) = root.buffers.first_mut() {
        buffer.uri = None;
        buffer.byte_length = (data.len() as u64).into();
    }
    let json = root.to_vec().map_err(Error::wrap("asset.gltf", path.display()))?;
    gltf::binary::Glb {
        header: gltf::binary::Header {
            magic: *b"glTF",
            version: 2,
            length: 0,
        },
        json: Cow::Owned(json),
        bin: (!data.is_empty()).then_some(Cow::Owned(data)),
    }
    .to_vec()
    .map_err(Error::wrap("asset.gltf", path.display()))
}

struct Reading<'a> {
    document: &'a gltf::Document,
    data: Vec<Vec<u8>>,
    order: Vec<usize>,
    skins: Vec<usize>,
    morphs: Vec<usize>,
    skeleton: Skeleton,
}

pub fn read_rig(glb: &[u8], folder: &str) -> Result<Rig> {
    rig_of(glb, folder, "")
}

fn rig_of(glb: &[u8], folder: &str, file: &str) -> Result<Rig> {
    let gltf::Gltf { document, blob } = read_gltf(glb, folder)?;
    let mut reading = Reading {
        data: vec![blob.unwrap_or_default()],
        order: vec![usize::MAX; document.nodes().len()],
        skins: Vec::new(),
        morphs: vec![0; document.nodes().len()],
        skeleton: Skeleton::default(),
        document: &document,
    };
    reading.joints();
    reading.binds()?;
    let parts = reading.parts()?;
    let clips = reading.clips()?;
    let place = |path: Option<String>| path.map(|uri| beside(folder, &uri));
    let materials = document
        .materials()
        .map(|material| {
            let found = read_material(&material, file);
            MaterialSource {
                cutout: material.alpha_mode() != gltf::material::AlphaMode::Opaque && !found.transparent,
                albedo: place(found.albedo),
                normal: place(found.normal),
                arm: place(found.arm),
                ..found
            }
        })
        .collect();
    Ok(Rig {
        materials,
        parts,
        skeleton: reading.skeleton,
        clips,
    })
}

fn local(node: &gltf::Node<'_>) -> Local {
    let (position, rotation, scale) = node.transform().decomposed();
    Local {
        position: position.into(),
        rotation: Quat::from_array(rotation).normalize(),
        scale: scale.into(),
    }
}

impl Reading<'_> {
    fn joints(&mut self) {
        let mut child = vec![false; self.document.nodes().len()];
        for node in self.document.nodes().flat_map(|node| node.children()) {
            child[node.index()] = true;
        }
        let mut waiting: Vec<_> = self
            .document
            .nodes()
            .filter(|node| !child[node.index()])
            .map(|node| (node, None))
            .collect();
        while let Some((node, parent)) = waiting.pop() {
            if self.order[node.index()] != usize::MAX {
                continue;
            }
            let joint = self.skeleton.joints.len();
            self.order[node.index()] = joint;
            self.skeleton.joints.push(Joint {
                name: node.name().unwrap_or("").to_owned(),
                parent,
                rest: local(&node),
            });
            waiting.extend(node.children().map(|child| (child, Some(joint))));
        }
    }

    fn joint(&self, node: usize) -> Result<usize> {
        match self.order.get(node) {
            Some(joint) if *joint != usize::MAX => Ok(*joint),
            _ => Err(damaged("a node is part of a cycle")),
        }
    }

    fn binds(&mut self) -> Result<()> {
        for skin in self.document.skins() {
            self.skins.push(self.skeleton.binds.len());
            let reader = skin.reader(|buffer| self.data.get(buffer.index()).map(Vec::as_slice));
            let inverses: Vec<_> = reader
                .read_inverse_bind_matrices()
                .into_iter()
                .flatten()
                .map(|matrix| Affine3A::from_mat4(Mat4::from_cols_array_2d(&matrix)))
                .collect();
            for (index, node) in skin.joints().enumerate() {
                self.skeleton.binds.push(Bind {
                    joint: self.joint(node.index())?,
                    inverse: inverses.get(index).copied().unwrap_or(Affine3A::IDENTITY),
                });
            }
        }
        Ok(())
    }

    fn parts(&mut self) -> Result<Vec<RigPart>> {
        let mut parts = Vec::new();
        for node in self.document.nodes() {
            let Some(mesh) = node.mesh() else { continue };
            let first_morph = self.skeleton.morphs.len();
            self.morphs[node.index()] = first_morph;
            let targets = mesh
                .primitives()
                .map(|part| part.morph_targets().len())
                .max()
                .unwrap_or(0);
            let given = node.weights().or(mesh.weights()).unwrap_or(&[]);
            self.skeleton
                .morphs
                .extend((0..targets).map(|target| given.get(target).copied().unwrap_or(0.0)));
            let rigid = if node.skin().is_none() {
                self.skeleton.binds.push(Bind {
                    joint: self.joint(node.index())?,
                    inverse: Affine3A::IDENTITY,
                });
                Some(self.skeleton.binds.len() - 1)
            } else {
                None
            };
            let first = node.skin().map_or(0, |skin| self.skins[skin.index()]);
            let count = node.skin().map_or(0, |skin| skin.joints().count());
            for primitive in mesh.primitives() {
                let mesh = read_primitive(&primitive, &self.data, Mat4::IDENTITY)?;
                let influences = match rigid {
                    Some(bind) => vec![
                        Influence {
                            binds: [narrow(bind)?, 0, 0, 0],
                            weights: [u16::MAX, 0, 0, 0],
                        };
                        mesh.vertices.len()
                    ],
                    None => self.influences(&primitive, first, count)?,
                };
                if influences.len() != mesh.vertices.len() {
                    return Err(damaged("vertices and weights differ in number"));
                }
                parts.push(RigPart {
                    material: primitive.material().index().unwrap_or(0),
                    morphs: self.deltas(&primitive, mesh.vertices.len())?,
                    mesh,
                    influences,
                    first_morph,
                });
            }
        }
        Ok(parts)
    }

    fn influences(
        &self,
        primitive: &gltf::Primitive<'_>,
        first: usize,
        count: usize,
    ) -> Result<Vec<Influence>> {
        let reader = primitive.reader(|buffer| self.data.get(buffer.index()).map(Vec::as_slice));
        let joints = reader
            .read_joints(0)
            .ok_or_else(|| damaged("a skinned part has no joints"))?;
        let weights = reader
            .read_weights(0)
            .ok_or_else(|| damaged("a skinned part has no weights"))?;
        joints
            .into_u16()
            .zip(weights.into_f32())
            .map(|(joints, weights)| {
                let mut binds = [0; 4];
                for (bind, joint) in binds.iter_mut().zip(joints) {
                    if usize::from(joint) >= count {
                        return Err(damaged("a vertex names a missing joint"));
                    }
                    *bind = narrow(first + usize::from(joint))?;
                }
                Ok(Influence {
                    binds,
                    weights: normalize(weights),
                })
            })
            .collect()
    }

    fn deltas(&self, primitive: &gltf::Primitive<'_>, vertices: usize) -> Result<Vec<Vec<MorphDelta>>> {
        let reader = primitive.reader(|buffer| self.data.get(buffer.index()).map(Vec::as_slice));
        reader
            .read_morph_targets()
            .map(|(positions, normals, _)| {
                let mut positions = positions.into_iter().flatten();
                let mut normals = normals.into_iter().flatten();
                let deltas: Vec<_> = (0..vertices)
                    .map(|_| MorphDelta {
                        position: positions.next().unwrap_or_default(),
                        normal: pack_delta(normals.next().unwrap_or_default()),
                    })
                    .collect();
                if deltas.iter().any(|delta| !Vec3::from(delta.position).is_finite()) {
                    return Err(damaged("a morph target is not finite"));
                }
                Ok(deltas)
            })
            .collect()
    }

    fn clips(&self) -> Result<Vec<Clip>> {
        self.document
            .animations()
            .map(|animation| {
                let tracks = animation
                    .channels()
                    .map(|channel| self.track(&channel))
                    .collect::<Result<Vec<_>>>()?;
                let ends = tracks.iter().filter_map(|track| track.times.last());
                Ok(Clip {
                    name: animation.name().unwrap_or("").to_owned(),
                    duration: ends.copied().fold(0.0, f32::max),
                    tracks,
                })
            })
            .collect()
    }

    fn track(&self, channel: &gltf::animation::Channel<'_>) -> Result<Track> {
        let reader = channel.reader(|buffer| self.data.get(buffer.index()).map(Vec::as_slice));
        let missing = || damaged("an animation has no keys");
        let times: Vec<f32> = reader.read_inputs().ok_or_else(missing)?.collect();
        let node = channel.target().node();
        let (channel_values, values) = match reader.read_outputs().ok_or_else(missing)? {
            ReadOutputs::Translations(values) => {
                let values: Vec<_> = values.map(Vec3::from).collect();
                let count = values.len();
                (Channel::Position(values), count)
            }
            ReadOutputs::Scales(values) => {
                let values: Vec<_> = values.map(Vec3::from).collect();
                let count = values.len();
                (Channel::Scale(values), count)
            }
            ReadOutputs::Rotations(values) => {
                let values: Vec<_> = values.into_f32().map(Quat::from_array).collect();
                let count = values.len();
                (Channel::Rotation(values), count)
            }
            ReadOutputs::MorphTargetWeights(values) => {
                let values: Vec<f32> = values.into_f32().collect();
                let targets = node
                    .mesh()
                    .and_then(|mesh| mesh.primitives().map(|part| part.morph_targets().len()).max())
                    .unwrap_or(0);
                let count = values.len().checked_div(targets).unwrap_or(0);
                let first = self.morphs[node.index()];
                (
                    Channel::Morphs {
                        first,
                        count: targets,
                        values,
                    },
                    count,
                )
            }
        };
        let (interpolation, width) = match channel.sampler().interpolation() {
            gltf::animation::Interpolation::Step => (Interpolation::Step, 1),
            gltf::animation::Interpolation::Linear => (Interpolation::Linear, 1),
            gltf::animation::Interpolation::CubicSpline => (Interpolation::Cubic, 3),
        };
        let sorted = times.windows(2).all(|pair| pair[0] < pair[1]);
        if times.is_empty() || !sorted || values < times.len() * width {
            return Err(damaged("animation keys are out of order or incomplete"));
        }
        Ok(Track {
            joint: self.joint(node.index())?,
            times,
            interpolation,
            channel: channel_values,
        })
    }
}

fn narrow(bind: usize) -> Result<u16> {
    u16::try_from(bind).map_err(|_| damaged("more than 65536 joints"))
}

pub(crate) fn normalize(weights: [f32; 4]) -> [u16; 4] {
    let weights = weights.map(|weight| if weight.is_finite() { weight.max(0.0) } else { 0.0 });
    let sum: f32 = weights.iter().sum();
    if sum <= 0.0 {
        return [u16::MAX, 0, 0, 0];
    }
    let mut packed = weights.map(|weight| (weight / sum * 65535.0) as u16);
    let rest = u16::MAX - packed.iter().sum::<u16>();
    let heaviest = (0..4).max_by_key(|index| packed[*index]).unwrap_or(0);
    packed[heaviest] += rest;
    packed
}

fn pack_delta(normal: [f32; 3]) -> u32 {
    let [x, y, z] = normal.map(|value| ((value * 0.25 + 0.5).clamp(0.0, 1.0) * 1022.0).round() as u32);
    x | y << 10 | z << 20
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn weights_sum_to_one() {
        for weights in [
            [0.5, 0.5, 0.5, 0.5],
            [0.1, 0.2, 0.3, 0.33],
            [1.0, 0.0, 0.0, 0.0],
            [0.0; 4],
        ] {
            assert_eq!(
                normalize(weights)
                    .iter()
                    .map(|part| u32::from(*part))
                    .sum::<u32>(),
                65535
            );
        }
        assert_eq!(pack_delta([0.0; 3]), 511 | 511 << 10 | 511 << 20);
    }

    #[test]
    fn a_rig_keeps_its_joints_weights_and_keys() {
        let mut data = Vec::new();
        let mut views = Vec::new();
        let mut store = |bytes: &[u8]| {
            views.push(format!(
                r#"{{"buffer":0,"byteOffset":{},"byteLength":{}}}"#,
                data.len(),
                bytes.len()
            ));
            data.extend_from_slice(bytes);
            data.resize(data.len().next_multiple_of(4), 0);
        };
        store(bytemuck::cast_slice(&[
            [0.0f32; 3],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
        ]));
        store(bytemuck::cast_slice(&[[0.0f32, 0.0, 1.0]; 3]));
        store(bytemuck::cast_slice(&[[0u8, 1, 0, 0]; 3]));
        store(bytemuck::cast_slice(&[[0.75f32, 0.25, 0.0, 0.0]; 3]));
        store(bytemuck::cast_slice(&[0u16, 1, 2]));
        store(bytemuck::cast_slice(&[0.0f32, 2.0]));
        store(bytemuck::cast_slice(&[[0.0f32; 3], [0.0, 4.0, 0.0]]));
        let json = format!(
            r#"{{"asset":{{"version":"2.0"}},"buffers":[{{"byteLength":{}}}],"bufferViews":[{}],
            "accessors":[
            {{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]}},
            {{"bufferView":1,"componentType":5126,"count":3,"type":"VEC3"}},
            {{"bufferView":2,"componentType":5121,"count":3,"type":"VEC4"}},
            {{"bufferView":3,"componentType":5126,"count":3,"type":"VEC4"}},
            {{"bufferView":4,"componentType":5123,"count":3,"type":"SCALAR"}},
            {{"bufferView":5,"componentType":5126,"count":2,"type":"SCALAR","min":[0],"max":[2]}},
            {{"bufferView":6,"componentType":5126,"count":2,"type":"VEC3"}}],
            "meshes":[{{"primitives":[{{"attributes":{{"POSITION":0,"NORMAL":1,"JOINTS_0":2,"WEIGHTS_0":3}},
            "indices":4,"targets":[{{"POSITION":0}}]}}],"weights":[0.5]}}],
            "nodes":[{{"name":"tip"}},{{"name":"root","children":[0],"translation":[0,1,0]}},{{"mesh":0,"skin":0}}],
            "skins":[{{"joints":[1,0]}}],
            "animations":[{{"name":"rise","samplers":[{{"input":5,"output":6}}],
            "channels":[{{"sampler":0,"target":{{"node":0,"path":"translation"}}}}]}}]}}"#,
            data.len(),
            views.join(",")
        );
        let folder = std::env::temp_dir().join(format!("thrust-rig-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("arm.glb");
        let glb = gltf::binary::Glb {
            header: gltf::binary::Header {
                magic: *b"glTF",
                version: 2,
                length: 0,
            },
            json: Cow::Owned(json.into_bytes()),
            bin: Some(Cow::Owned(data)),
        };
        fs::write(&path, glb.to_vec().unwrap()).unwrap();
        let cooked = cook(&path).unwrap();
        fs::remove_dir_all(&folder).unwrap();
        let rig = read_rig(&cooked, "models").unwrap();
        let joints = &rig.skeleton.joints;
        let tip = joints.iter().position(|joint| joint.name == "tip").unwrap();
        let root = joints[tip].parent.unwrap();
        assert!(root < tip && joints[root].name == "root");
        assert_eq!(joints[root].rest.position, Vec3::Y);
        let binds: Vec<_> = rig.skeleton.binds.iter().map(|bind| bind.joint).collect();
        assert_eq!(binds, [root, tip]);
        let part = &rig.parts[0];
        assert_eq!(
            (part.influences.len(), part.influences[0].binds),
            (3, [0, 1, 0, 0])
        );
        assert_eq!(part.morphs[0][1].position, [1.0, 0.0, 0.0]);
        assert_eq!(rig.skeleton.morphs, [0.5]);
        assert_eq!((rig.clips[0].duration, rig.clips[0].tracks[0].joint), (2.0, tip));
        assert!(read_rig(&cooked[..cooked.len() / 2], "").is_err());
        thrust_counting::harm(&cooked, 300_000, 1 << 24, |bytes| {
            let _ = read_rig(bytes, "");
        });
    }
}
