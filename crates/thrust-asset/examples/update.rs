use std::path::Path;
use std::process::ExitCode;
use thrust_asset::{UpdateKey, UpdateProof, apply_update, make_update};
use thrust_core::{Error, Result};

const USAGE: &str = "update key <new key file> | make <old pack> <new pack> <update> <key file> | apply <old pack> <update> <target> <proof>";

fn hex(bytes: [u8; 32]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn bytes(text: &str) -> Result<[u8; 32]> {
    let text = text.trim();
    let wrong = || Error::new("update.key", "a key is 64 digits from 0 to f");
    if text.len() != 64 || !text.is_ascii() {
        return Err(wrong());
    }
    let mut bytes = [0; 32];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).map_err(|_| wrong())?;
    }
    Ok(bytes)
}

fn run(words: &[&str]) -> Result<()> {
    match words {
        ["key", file] => {
            let key = UpdateKey::random()?;
            let failed = || Error::wrap("update.key", *file);
            let mut options = std::fs::OpenOptions::new();
            let mut target = options
                .write(true)
                .create_new(true)
                .open(file)
                .map_err(failed())?;
            std::io::Write::write_all(&mut target, hex(key.secret()).as_bytes()).map_err(failed())?;
            println!("keep {file} secret, build this proof into the game:");
            println!("{}", hex(key.proof().0));
        }
        ["make", old, new, update, key] => {
            let secret = std::fs::read_to_string(key).map_err(Error::wrap("update.key", *key))?;
            let key = UpdateKey::new(bytes(&secret)?);
            make_update(Path::new(old), Path::new(new), Path::new(update), &key)?;
            let size = |path: &str| std::fs::metadata(path).map_or(0, |data| data.len());
            println!("{update}: {} bytes for a pack of {}", size(update), size(new));
        }
        ["apply", old, update, target, proof] => {
            let proof = UpdateProof(bytes(proof)?);
            apply_update(Path::new(old), Path::new(update), Path::new(target), &proof)?;
            println!("{target} is up to date");
        }
        _ => return Err(Error::new("update.usage", USAGE)),
    }
    Ok(())
}

fn main() -> ExitCode {
    let words: Vec<_> = std::env::args().skip(1).collect();
    let words: Vec<_> = words.iter().map(String::as_str).collect();
    match run(&words) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
