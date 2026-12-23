use std::path::Path;
use std::{env, fs};

const ICON: u16 = 3;
const ICON_GROUP: u16 = 14;
const FIRST_IMAGE: u16 = 32001;
const ENGINE_ICON: u16 = 32000;
const DIRECTORY_BYTES: usize = 6;
const ENTRY_BYTES: usize = 16;

fn append(file: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    file.extend((data.len() as u32).to_le_bytes());
    file.extend(32u32.to_le_bytes());
    for part in [0xffff, kind, 0xffff, id] {
        file.extend(part.to_le_bytes());
    }
    file.extend([0; 16]);
    file.extend(data);
    file.resize(file.len().next_multiple_of(4), 0);
}

fn compile(icon: &[u8]) -> Vec<u8> {
    let word = |at: usize| u32::from_le_bytes([icon[at], icon[at + 1], icon[at + 2], icon[at + 3]]) as usize;
    let count = u16::from_le_bytes([icon[4], icon[5]]);
    let mut file = Vec::new();
    append(&mut file, 0, 0, &[]);
    let mut group = icon[..DIRECTORY_BYTES].to_vec();
    for image in 0..count {
        let entry = DIRECTORY_BYTES + image as usize * ENTRY_BYTES;
        let (length, start) = (word(entry + 8), word(entry + 12));
        append(&mut file, ICON, FIRST_IMAGE + image, &icon[start..start + length]);
        group.extend(&icon[entry..entry + 12]);
        group.extend((FIRST_IMAGE + image).to_le_bytes());
    }
    append(&mut file, ICON_GROUP, ENGINE_ICON, &group);
    file
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=icon.ico");
    if env::var("CARGO_CFG_TARGET_ENV")? != "msvc" {
        return Ok(());
    }
    let folder = env::var("OUT_DIR")?;
    fs::write(
        Path::new(&folder).join("thrust-icon.lib"),
        compile(&fs::read("icon.ico")?),
    )?;
    println!("cargo::rustc-link-search=native={folder}");
    println!("cargo::rustc-link-lib=dylib=thrust-icon");
    Ok(())
}
