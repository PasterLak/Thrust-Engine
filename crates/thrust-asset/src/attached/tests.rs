use super::*;
use crate::{
    AssetStore, Detail, MaterialSource, TextureJob, TextureKind, load_model, load_rig, load_texture,
};
use image::{Rgba, RgbaImage};
use std::io::Cursor;

fn picture() -> Vec<u8> {
    let image = RgbaImage::from_fn(8, 8, |x, _| Rgba([200, 40, 40, if x < 4 { 255 } else { 0 }]));
    let mut bytes = Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    bytes.into_inner()
}

fn to_base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for part in bytes.chunks(3) {
        let held = (0..3).fold(0, |held, index| {
            held << 8 | u32::from(*part.get(index).unwrap_or(&0))
        });
        for index in 0..4 {
            let letter = LETTERS[(held >> (18 - index * 6) & 63) as usize];
            text.push(if index <= part.len() { letter.into() } else { '=' });
        }
    }
    text
}

fn document(buffer: &str, image: &str, picture: usize) -> String {
    let whole = 36 + picture;
    format!(
        r#"{{"asset":{{"version":"2.0"}},"buffers":[{{{buffer}"byteLength":{whole}}}],
        "bufferViews":[{{"buffer":0,"byteLength":36}},
        {{"buffer":0,"byteOffset":36,"byteLength":{picture}}}],
        "accessors":[{{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3",
        "min":[0,0,0],"max":[1,1,0]}}],
        "extensionsUsed":["KHR_materials_emissive_strength"],
        "materials":[{{"alphaMode":"MASK","emissiveFactor":[0,0.5,0],
        "extensions":{{"KHR_materials_emissive_strength":{{"emissiveStrength":4}}}},
        "pbrMetallicRoughness":{{"baseColorTexture":{{"index":0}},
        "baseColorFactor":[0.5,0.25,1,1],"roughnessFactor":0.25,"metallicFactor":0.75}}}}],
        "textures":[{{"source":0}}],"images":[{{{image}}}],
        "meshes":[{{"primitives":[{{"attributes":{{"POSITION":0}},"material":0}}]}}],
        "nodes":[{{"mesh":0}}],"scenes":[{{"nodes":[0]}}],"scene":0}}"#
    )
}

fn check(store: &AssetStore, material: &MaterialSource, albedo: &str) {
    assert_eq!(material.albedo.as_deref(), Some(albedo));
    assert!(material.cutout);
    assert_eq!(material.color, [0.5, 0.25, 1.0]);
    assert_eq!((material.roughness, material.metal), (0.25, 0.75));
    assert_eq!(material.emissive, [0.0, 2.0, 0.0]);
    let job = TextureJob {
        path: albedo.to_owned(),
        kind: TextureKind::ColorCutout,
    };
    let texture = load_texture(&job, store, 64).unwrap();
    assert_eq!(texture.size, [8, 8]);
    let shown = [0, 16].map(|block| {
        let [low, high, codes] = [0, 1, 2].map(|byte| texture.data[block + byte]);
        match codes & 7 {
            0 => low,
            1 => high,
            6 if low <= high => 0,
            7 if low <= high => 255,
            code => panic!("code {code} between {low} and {high}"),
        }
    });
    assert_eq!(shown, [255, 0]);
}

#[test]
fn pictures_and_points_within_a_model_are_found() {
    let root = std::env::temp_dir().join(format!("thrust-attached-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let picture = picture();
    let corners = [[0.0f32; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let data = [bytemuck::cast_slice(&corners), &picture[..]].concat();
    let view = r#""bufferView":1,"mimeType":"image/png""#;
    let glb = gltf::binary::Glb {
        header: gltf::binary::Header {
            magic: *b"glTF",
            version: 2,
            length: 0,
        },
        json: Cow::Owned(document("", view, picture.len()).into_bytes()),
        bin: Some(Cow::Borrowed(&data)),
    };
    fs::write(root.join("a 100%25.glb"), glb.to_vec().unwrap()).unwrap();
    let written = |bytes: &[u8]| format!("data:application/octet-stream;base64,{}", to_base64(bytes));
    let buffer = format!(r#""uri":"{}","#, written(&data));
    let image = format!(r#""uri":"{}""#, written(&picture));
    fs::write(root.join("b.gltf"), document(&buffer, &image, picture.len())).unwrap();
    fs::write(root.join("my leaf.png"), &picture).unwrap();
    let outside = document(&buffer, r#""uri":"my%20leaf.png""#, picture.len());
    fs::write(root.join("c.gltf"), outside).unwrap();
    let store = AssetStore::folder(&root, &root.join("cache"));
    for (model, albedo) in [
        ("a 100%25.glb", "a 100%25.glb#0"),
        ("b.gltf", "b.gltf#0"),
        ("c.gltf", "my leaf.png"),
    ] {
        let loaded = load_model(&store, model, Detail::Full).unwrap();
        check(&store, &loaded.materials[0], albedo);
        let mesh = &loaded.parts[0].mesh;
        assert_eq!(mesh.indices, [0, 1, 2]);
        let normal = crate::decode_normal(mesh.vertices[0].normal);
        assert!(normal[2] > 0.999, "{normal:?}");
        check(&store, &load_rig(&store, model).unwrap().materials[0], albedo);
    }
    let missing = TextureJob {
        path: "b.gltf#7".into(),
        kind: TextureKind::Color,
    };
    assert!(load_texture(&missing, &store, 64).is_err());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn letters_become_the_same_bytes() {
    for length in 0..20u8 {
        let bytes: Vec<u8> = (0..length).map(|index| index.wrapping_mul(91)).collect();
        assert_eq!(from_base64(&to_base64(&bytes)), Some(bytes));
    }
    assert_eq!(from_base64("ab c"), None);
    assert_eq!(local_path("a%20b%2"), "a b%2");
}

fn plain(color: [u8; 3]) -> String {
    let image = RgbaImage::from_pixel(4, 4, Rgba([color[0], color[1], color[2], 255]));
    let mut bytes = Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    format!("data:image/png;base64,{}", to_base64(&bytes.into_inner()))
}

#[test]
fn light_kept_in_corners_comes_only_from_its_own_map() {
    let root = std::env::temp_dir().join(format!("thrust-blend-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let rough = r#""pbrMetallicRoughness":{"metallicRoughnessTexture":{"index":0}}"#;
    let shade = r#""occlusionTexture":{"index":1,"strength":0.5}"#;
    let materials = [
        format!("{{{rough}}}"),
        format!("{{{rough},{shade}}}"),
        format!("{{{shade}}}"),
        format!(r#"{{{rough},"occlusionTexture":{{"index":0}}}}"#),
        r#"{"pbrMetallicRoughness":{"metallicRoughnessTexture":{"index":2}}}"#.to_owned(),
        format!(r#"{{{rough},"occlusionTexture":{{"index":1,"texCoord":1}}}}"#),
    ];
    let text = format!(
        r#"{{"asset":{{"version":"2.0"}},"materials":[{}],
        "textures":[{{"source":0}},{{"source":1}},{{"source":2}}],
        "images":[{{"uri":"{}"}},{{"uri":"shade.png"}},{{"name":"wall_arm","uri":"{}"}}]}}"#,
        materials.join(","),
        plain([0, 128, 255]),
        plain([64, 128, 0])
    );
    fs::write(root.join("arm.gltf"), text).unwrap();
    let paint = |level: u8| {
        let picture = [level, 9, 9, 255].repeat(64);
        crate::save_png(&root.join("shade.png"), [8, 8], &picture).unwrap();
    };
    paint(55);
    let store = AssetStore::folder(&root, &root.join("cache"));
    let maps: Vec<_> = load_model(&store, "arm.gltf", Detail::Full)
        .unwrap()
        .materials
        .into_iter()
        .map(|material| material.arm.unwrap())
        .collect();
    let rig = load_rig(&store, "arm.gltf").unwrap().materials;
    assert!(
        rig.iter()
            .map(|material| material.arm.as_ref())
            .eq(maps.iter().map(Some))
    );
    let wanted = [
        "#arm0-x-100",
        "#arm0-1-50",
        "#armx-1-50",
        "#0",
        "#2",
        "#arm0-x-100",
    ];
    assert_eq!(maps, wanted.map(|part| format!("arm.gltf{part}")));
    let look = |map: &str| {
        let job = TextureJob {
            path: map.to_owned(),
            kind: TextureKind::Data,
        };
        let plain = crate::TextureCoding::Plain;
        let texture = crate::load_texture_as(&job, &store, 64, plain).unwrap();
        [texture.data[0], texture.data[1], texture.data[2]]
    };
    assert_eq!(look(&maps[0]), [255, 128, 255]);
    assert_eq!(look(&maps[1]), [155, 128, 255]);
    assert_eq!(look(&maps[2]), [155, 255, 255]);
    assert_eq!(look(&maps[3]), [0, 128, 255]);
    assert_eq!(look(&maps[4]), [64, 128, 0]);
    std::thread::sleep(std::time::Duration::from_millis(20));
    paint(255);
    assert_eq!(look(&maps[1]), [255, 128, 255]);
    for part in ["armx-x-50", "arm0-1", "arm0-1-101", "arm0-1-5-5", "arm0-7-50"] {
        let job = TextureJob {
            path: format!("arm.gltf#{part}"),
            kind: TextureKind::Data,
        };
        assert!(load_texture(&job, &store, 64).is_err(), "{part}");
    }
    fs::remove_dir_all(&root).unwrap();
}
