use gltf::accessor::{DataType, Dimensions};
use gltf::animation::Property;
use gltf::json::validation::Checked;
use gltf::{Accessor, Document, Gltf, Semantic};
use std::path::Path;
use thrust_core::{Error, Result};

const HEADER: usize = 12;
const MOST_ITEMS: usize = 1 << 28;
const MOST_IMPLIED: usize = 1 << 20;
const LARGEST_FILE: usize = u32::MAX as usize;

fn is_whole(glb: &[u8]) -> bool {
    let length = glb.get(8..).and_then(|rest| rest.first_chunk::<4>());
    length.is_some_and(|length| (HEADER..=glb.len()).contains(&(u32::from_le_bytes(*length) as usize)))
}

fn holds(accessor: &Accessor<'_>, kinds: &[DataType], shape: Dimensions) -> bool {
    kinds.contains(&accessor.data_type()) && accessor.dimensions() == shape
}

fn is_sound(accessor: &Accessor<'_>) -> bool {
    let most = match accessor.view() {
        Some(_) => MOST_ITEMS,
        None => MOST_IMPLIED,
    };
    let sparse = accessor.sparse();
    (1..=most).contains(&accessor.count())
        && accessor.offset() < LARGEST_FILE
        && sparse.is_none_or(|sparse| {
            let offsets = [sparse.indices().offset(), sparse.values().offset()];
            (1..=accessor.count()).contains(&sparse.count())
                && offsets.iter().all(|offset| *offset < LARGEST_FILE)
        })
}

fn is_readable(document: &Document) -> bool {
    const COUNTS: [DataType; 3] = [DataType::U8, DataType::U16, DataType::U32];
    const SHARES: [DataType; 3] = [DataType::U8, DataType::U16, DataType::F32];
    let reals = |accessor: &Accessor<'_>, shape| holds(accessor, &[DataType::F32], shape);
    let attribute = |(semantic, accessor): (Semantic, Accessor<'_>)| match semantic {
        Semantic::Positions | Semantic::Normals => reals(&accessor, Dimensions::Vec3),
        Semantic::TexCoords(_) => holds(&accessor, &SHARES, Dimensions::Vec2),
        Semantic::Joints(_) => holds(&accessor, &COUNTS[..2], Dimensions::Vec4),
        Semantic::Weights(_) => holds(&accessor, &SHARES, Dimensions::Vec4),
        _ => true,
    };
    let vectors =
        |accessor: Option<Accessor<'_>>| accessor.is_none_or(|accessor| reals(&accessor, Dimensions::Vec3));
    let mut parts = document.meshes().flat_map(|mesh| mesh.primitives());
    let mut channels = document.animations().flat_map(|animation| animation.channels());
    let mut skins = document.skins().filter_map(|skin| skin.inverse_bind_matrices());
    let small = |size: usize| size < LARGEST_FILE;
    document
        .views()
        .all(|view| small(view.offset()) && small(view.length()))
        && document.accessors().all(|accessor| is_sound(&accessor))
        && parts.all(|part| {
            part.attributes().all(attribute)
                && part
                    .indices()
                    .is_none_or(|indices| holds(&indices, &COUNTS, Dimensions::Scalar))
                && part
                    .morph_targets()
                    .all(|target| vectors(target.positions()) && vectors(target.normals()))
        })
        && channels.all(|channel| {
            let sampler = channel.sampler();
            let (times, values) = (sampler.input(), sampler.output());
            let packed = values.data_type() != DataType::U32;
            reals(&times, Dimensions::Scalar)
                && match channel.target().property() {
                    Property::Translation | Property::Scale => reals(&values, Dimensions::Vec3),
                    Property::Rotation => packed && values.dimensions() == Dimensions::Vec4,
                    Property::MorphTargetWeights => packed && values.dimensions() == Dimensions::Scalar,
                }
        })
        && skins.all(|matrices| reals(&matrices, Dimensions::Mat4))
}

pub(crate) fn read_gltf(bytes: &[u8], name: &str) -> Result<Gltf> {
    let damaged = || Error::new("asset.gltf", format!("{name} is damaged"));
    if bytes.starts_with(b"glTF") && !is_whole(bytes) {
        return Err(damaged());
    }
    let wrap = || Error::wrap("asset.gltf", name);
    let Gltf { document, blob } = Gltf::from_slice_without_validation(bytes).map_err(wrap())?;
    let root = document.into_json();
    let mut parts = root.meshes.iter().flat_map(|mesh| &mesh.primitives);
    let known = |index: usize| index < root.accessors.len();
    let mut animations = root.animations.iter();
    let pictures = root.materials.iter().flat_map(|material| {
        let surface = &material.pbr_metallic_roughness;
        let looks = [&surface.base_color_texture, &surface.metallic_roughness_texture];
        let looks = looks.into_iter().flatten().map(|info| info.index);
        looks.chain(material.normal_texture.as_ref().map(|info| info.index))
    });
    let drawn = pictures
        .into_iter()
        .all(|index| index.value() < root.textures.len())
        && root
            .textures
            .iter()
            .all(|texture| texture.source.value() < root.images.len())
        && root.images.iter().all(|image| match &image.buffer_view {
            Some(view) => view.value() < root.buffer_views.len() && image.mime_type.is_some(),
            None => image.uri.is_some(),
        });
    let whole = drawn
        && parts.all(|part| part.attributes.values().all(|index| known(index.value())))
        && animations.all(|animation| {
            let samplers = &animation.samplers;
            samplers.iter().all(|sampler| {
                known(sampler.input.value())
                    && known(sampler.output.value())
                    && matches!(sampler.interpolation, Checked::Valid(_))
            }) && animation.channels.iter().all(|channel| {
                channel.sampler.value() < samplers.len()
                    && channel.target.node.value() < root.nodes.len()
                    && matches!(channel.target.path, Checked::Valid(_))
            })
        });
    if !whole {
        return Err(damaged());
    }
    let document = Document::from_json(root).map_err(wrap())?;
    if !is_readable(&document) {
        return Err(damaged());
    }
    Ok(Gltf { document, blob })
}

pub(crate) fn open_gltf(path: &Path) -> Result<Gltf> {
    let bytes = std::fs::read(path).map_err(Error::wrap("asset.gltf", path.display()))?;
    read_gltf(&bytes, &path.to_string_lossy())
}
