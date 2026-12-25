use super::*;
use std::path::PathBuf;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = format!("thrust-saves-{name}-{}", std::process::id());
        Self(std::env::temp_dir().join(folder))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn save(version: u32, body: &[u8]) -> Save {
    Save {
        version,
        info: b"Harbour".to_vec(),
        body: body.to_vec(),
    }
}

#[test]
fn a_save_comes_back_and_is_listed() -> Result<()> {
    let folder = Folder::new("list");
    let saves = Saves::at(&folder.0)?;
    let body: Vec<u8> = (0..100_003).map(|index| (index * 7) as u8).collect();
    saves.write("first", &save(3, &body))?;
    std::thread::sleep(Duration::from_millis(5));
    saves.write("second", &save(3, b""))?;
    let loaded = saves.read("first")?;
    assert!(loaded.save == save(3, &body) && !loaded.from_backup);
    let list = saves.list()?;
    let slots: Vec<_> = list.iter().map(|entry| entry.slot.as_str()).collect();
    assert_eq!(slots, ["second", "first"]);
    assert!(list[1].info == b"Harbour" && list[1].bytes > 100_003);
    saves.delete("second")?;
    assert!(saves.list()?.len() == 1 && saves.read("second").is_err());
    for wrong in ["", "../up", "A", "a b"] {
        assert!(saves.write(wrong, &save(1, b"")).is_err());
    }
    Ok(())
}

#[test]
fn a_damaged_file_gives_way_to_the_one_before() -> Result<()> {
    let folder = Folder::new("damage");
    let saves = Saves::at(&folder.0)?;
    saves.write("slot", &save(1, b"old and good"))?;
    saves.write("slot", &save(1, b"new and good"))?;
    let path = folder.0.join("slot.save");
    let whole = std::fs::read(&path).map_err(Error::wrap("test", "read"))?;
    let put = |bytes: &[u8]| std::fs::write(&path, bytes).map_err(Error::wrap("test", "write"));
    for place in 0..whole.len() {
        let mut bytes = whole.clone();
        bytes[place] ^= 0x10;
        put(&bytes)?;
        let loaded = saves.read("slot")?;
        assert!(
            loaded.from_backup && loaded.save.body == b"old and good",
            "{place}"
        );
    }
    for length in [0, 5, HEAD, whole.len() - 1] {
        put(&whole[..length])?;
        assert!(saves.read("slot")?.from_backup && saves.list()?.len() == 1);
    }
    saves.write("slot", &save(1, b"after"))?;
    put(b"")?;
    assert_eq!(saves.read("slot")?.save.body, b"old and good");
    Ok(())
}

#[test]
fn old_versions_are_brought_up_step_by_step() -> Result<()> {
    fn second(mut body: Vec<u8>) -> Result<Vec<u8>> {
        body.push(b'2');
        Ok(body)
    }
    fn third(mut body: Vec<u8>) -> Result<Vec<u8>> {
        body.push(b'3');
        Ok(body)
    }
    let folder = Folder::new("upgrade");
    let saves = Saves::at(&folder.0)?;
    let upgrades: [Upgrade; 2] = [second, third];
    for (version, wanted) in [(1, "x23"), (2, "x3"), (3, "x")] {
        saves.write("slot", &save(version, b"x"))?;
        let loaded = saves.read_as("slot", 3, &upgrades)?;
        assert!(loaded.save.body == wanted.as_bytes() && loaded.save.version == 3);
    }
    for version in [0, 4] {
        saves.write("slot", &save(version, b"x"))?;
        assert!(saves.read_as("slot", 3, &upgrades).is_err());
    }
    Ok(())
}

#[test]
fn writing_later_ends_even_when_the_game_does() -> Result<()> {
    let folder = Folder::new("later");
    let mut saves = Saves::at(&folder.0)?;
    saves.write_later("slot", save(1, &[7; 1 << 20]))?;
    assert!(saves.busy() && saves.write_later("slot", save(1, b"")).is_err());
    while saves.written().is_none() {
        std::thread::yield_now();
    }
    assert!(!saves.busy());
    saves.write_later("slot", save(2, &[8; 1 << 20]))?;
    drop(saves);
    assert_eq!(Saves::at(&folder.0)?.read("slot")?.save.version, 2);
    Ok(())
}
