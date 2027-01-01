use crate::attached::{blend_pictures, file_on_disk, local_path};
use crate::texture::alpha_path;
use std::fs::{self, Metadata};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use thrust_core::{Error, Fnv, Result};

const PICTURES: [&str; 9] = ["png", "jpg", "jpeg", "tga", "bmp", "tif", "tiff", "webp", "dds"];

pub(crate) fn stamp(key: u64, file: &Path) -> Result<u64> {
    let pictures = blend_pictures(file);
    let file = &*file_on_disk(file);
    let metadata = fs::metadata(file).map_err(Error::wrap("asset.missing", file.display()))?;
    let mut hash = write(Fnv::default().write(&key.to_le_bytes()), &metadata);
    for companion in companions(file).into_iter().chain(pictures) {
        if let Ok(metadata) = fs::metadata(&companion) {
            hash = write(hash.write(companion.as_os_str().as_encoded_bytes()), &metadata);
        }
    }
    Ok(hash.finish())
}

fn write(hash: Fnv, metadata: &Metadata) -> Fnv {
    let modified = metadata.modified().ok();
    let modified = modified.and_then(|time| time.duration_since(UNIX_EPOCH).ok());
    let modified = modified.map_or(0, |time| time.as_nanos());
    hash.write(&metadata.len().to_le_bytes())
        .write(&modified.to_le_bytes())
}

fn companions(file: &Path) -> Vec<PathBuf> {
    let ending = file.extension().and_then(|ending| ending.to_str());
    let ending = ending.unwrap_or("").to_ascii_lowercase();
    if PICTURES.contains(&ending.as_str()) {
        return vec![alpha_path(file)];
    }
    if ending != "gltf" {
        return Vec::new();
    }
    let document = fs::read(file)
        .ok()
        .and_then(|bytes| gltf::Gltf::from_slice_without_validation(&bytes).ok());
    let Some(document) = document else {
        return Vec::new();
    };
    let folder = file.parent().unwrap_or(Path::new("."));
    let json = document.document.into_json();
    let buffers = json.buffers.into_iter().filter_map(|buffer| buffer.uri);
    let pictures = json.images.into_iter().filter_map(|image| image.uri);
    let outside = |uri: &String| !uri.starts_with("data:");
    buffers
        .filter(outside)
        .map(|uri| folder.join(local_path(&uri)))
        .chain(
            pictures
                .filter(outside)
                .map(|uri| alpha_path(&folder.join(local_path(&uri)))),
        )
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_companion_changes_the_stamp() {
        let root = std::env::temp_dir().join(format!("thrust-stamp-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let model = r#"{"asset":{"version":"2.0"},"buffers":[{"uri":"a.bin","byteLength":4},
            {"uri":"data:,","byteLength":4}],"images":[{"uri":"leaf.jpg"}]}"#;
        for (name, bytes) in [
            ("a.gltf", model.as_bytes()),
            ("a.bin", b"1234"),
            ("leaf.jpg", b"x"),
            ("b.jpg", b"x"),
        ] {
            fs::write(root.join(name), bytes).unwrap();
        }
        let stamps = || ["a.gltf", "leaf.jpg", "b.jpg"].map(|name| stamp(1, &root.join(name)).unwrap());
        let first = stamps();
        assert_eq!(stamps(), first);
        fs::write(root.join("a.bin"), b"12345678").unwrap();
        let second = stamps();
        fs::write(root.join("leaf.alpha.png"), b"y").unwrap();
        let third = stamps();
        fs::write(root.join("leaf.alpha.png"), b"yy").unwrap();
        let fourth = stamps();
        fs::remove_dir_all(&root).unwrap();
        assert_ne!(first[0], second[0]);
        assert_eq!(first[1..], second[1..]);
        for (before, after) in [(second, third), (third, fourth)] {
            assert_ne!(before[0], after[0]);
            assert_ne!(before[1], after[1]);
            assert_eq!(before[2], after[2]);
        }
    }
}
