use super::*;
use crate::AssetStore;
use std::path::PathBuf;

struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("thrust-update-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn pack(&self, name: &str, parts: &[(&str, Vec<u8>)]) -> PathBuf {
        let store = AssetStore::folder(&self.0, &self.file("cache"));
        for (name, bytes) in parts {
            store.embed(name, bytes.clone());
        }
        let file = self.file(name);
        store.export(&file).unwrap();
        file
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn noise(seed: u64, length: usize) -> Vec<u8> {
    let mut random = thrust_core::Random::new(seed);
    (0..length).map(|_| random.next_u64() as u8).collect()
}

fn two_packs(place: &Place) -> [PathBuf; 2] {
    let old = [
        ("same", noise(1, 100_000)),
        ("changed", noise(2, 3000)),
        ("gone", noise(3, 500)),
    ];
    let new = [
        ("same", noise(1, 100_000)),
        ("changed", noise(4, 3000)),
        ("added", noise(5, 700)),
    ];
    [place.pack("old.pack", &old), place.pack("new.pack", &new)]
}

#[test]
fn an_update_carries_only_what_changed() {
    let place = Place::new("small");
    let [old, new] = two_packs(&place);
    let key = UpdateKey::new([7; 32]);
    let (update, target) = (place.file("update"), place.file("game.pack"));
    make_update(&old, &new, &update, &key).unwrap();
    assert!(fs::metadata(&update).unwrap().len() < 4500);
    apply_update(&old, &update, &target, &key.proof()).unwrap();
    assert_eq!(fs::read(&target).unwrap(), fs::read(&new).unwrap());
    apply_update(&old, &update, &old, &key.proof()).unwrap();
    assert_eq!(fs::read(&old).unwrap(), fs::read(&new).unwrap());
    let store = AssetStore::pack(&old).unwrap();
    assert_eq!(store.embedded("changed").unwrap(), noise(4, 3000));
    assert!(store.embedded("gone").is_err());
}

#[test]
fn foreign_and_harmed_updates_change_nothing() {
    let place = Place::new("foreign");
    let [old, new] = two_packs(&place);
    let key = UpdateKey::new([7; 32]);
    let (update, hurt) = (place.file("update"), place.file("hurt"));
    let target = place.file("game.pack");
    make_update(&old, &new, &update, &key).unwrap();
    let stranger = UpdateKey::new([8; 32]).proof();
    let refused = |old: &Path, update: &Path, proof: &UpdateProof| {
        let code = apply_update(old, update, &target, proof).unwrap_err().code;
        assert!(!target.exists());
        code
    };
    assert_eq!(refused(&old, &update, &stranger), "asset.update_signature");
    assert_eq!(refused(&new, &update, &key.proof()), "asset.update_base");
    let bytes = fs::read(&update).unwrap();
    for at in [0, 20, 100, 210, 240, bytes.len() - 1] {
        let mut bytes = bytes.clone();
        bytes[at] ^= 1;
        fs::write(&hurt, bytes).unwrap();
        refused(&old, &hurt, &key.proof());
    }
    thrust_counting::harm(&bytes, 60, 1 << 24, |harmed| {
        fs::write(&hurt, harmed).unwrap();
        if harmed != bytes {
            refused(&old, &hurt, &key.proof());
        }
    });
    let left = fs::read_dir(&place.0).unwrap();
    let partial = |name: &str| name.ends_with(".partial");
    assert!(
        !left
            .flatten()
            .any(|file| partial(&file.file_name().to_string_lossy()))
    );
}
