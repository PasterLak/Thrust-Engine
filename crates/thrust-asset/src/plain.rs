use crate::store::{key, read_table, table};
use crate::texture::{cooked_texture, settings};
use crate::{AssetStore, TextureCoding, TextureJob};
use std::path::Path;
use thrust_core::{Error, Result, parallel};

pub(crate) const PLAIN: &[u8; 8] = b"THRPLN01";

pub fn write_plain_pack(
    path: &Path,
    jobs: &[TextureJob],
    store: &AssetStore,
    coding: TextureCoding,
    side: u32,
) -> Result<usize> {
    let mut entries = parallel::map(jobs, |job| {
        let bytes = cooked_texture(job, store, side, coding)?;
        Ok((key(&job.path, &settings(job, coding)), bytes))
    })?;
    entries.sort_unstable_by_key(|(key, _)| *key);
    let sizes: Vec<_> = entries
        .iter()
        .map(|(key, bytes)| (*key, bytes.len(), bytes.len()))
        .collect();
    let mut output = table(PLAIN, &sizes);
    output.extend(entries.iter().flat_map(|(_, bytes)| bytes));
    std::fs::write(path, &output).map_err(Error::wrap("asset.write", path.display()))?;
    Ok(output.len())
}

impl AssetStore {
    pub fn memory(bytes: Vec<u8>) -> Result<Self> {
        let entries = read_table(PLAIN, &mut &bytes[..], bytes.len() as u64)
            .ok_or_else(|| Error::new("asset.pack", "the pack is damaged or has another version"))?;
        Ok(Self::held(bytes, entries))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{TextureKind, load_texture_as, save_png, texture_size};

    #[test]
    fn a_plain_pack_holds_textures_up_to_its_side() {
        let root = std::env::temp_dir().join(format!("thrust-plain-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        save_png(&root.join("a.png"), [64, 64], &[90; 64 * 64 * 4]).unwrap();
        let folder = AssetStore::folder(&root, &root);
        let job = TextureJob {
            path: "a.png".into(),
            kind: TextureKind::Color,
        };
        let coding = TextureCoding::Bc;
        let whole = load_texture_as(&job, &folder, 2048, coding).unwrap();
        for (side, limit, expected) in [(2048, 2048, 64), (2048, 16, 16), (16, 2048, 16)] {
            let file = root.join("plain.pack");
            write_plain_pack(&file, std::slice::from_ref(&job), &folder, coding, side).unwrap();
            let bytes = std::fs::read(&file).unwrap();
            assert!(AssetStore::memory(bytes[..bytes.len() - 1].to_vec()).is_err());
            let store = AssetStore::memory(bytes).unwrap();
            let texture = load_texture_as(&job, &store, limit, coding).unwrap();
            assert_eq!(texture.size, [expected; 2]);
            assert_eq!(texture_size(&job, &store, coding).unwrap(), [side.min(64); 2]);
            assert!(whole.data.ends_with(&texture.data));
            assert!(load_texture_as(&job, &store, limit, TextureCoding::Etc2).is_err());
        }
        std::fs::remove_dir_all(&root).unwrap();
    }
}
