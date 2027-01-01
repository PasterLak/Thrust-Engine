use std::io::Write;
use std::process::ExitCode;
use thrust_core::{Error, Result};
use thrust_mods::{Mod, ModLimits};

fn run() -> Result<()> {
    let words: Vec<_> = std::env::args().skip(1).collect();
    let [file, function, input] = words.as_slice() else {
        return Err(Error::new("mods.usage", "try_mod <file.wasm> <function> <text>"));
    };
    let code = std::fs::read(file).map_err(Error::wrap("mods.file", file))?;
    let mut loaded = Mod::load(&code, ModLimits::default())?;
    let answer = loaded.call(function, input.as_bytes())?;
    std::io::stdout()
        .write_all(answer)
        .map_err(Error::wrap("mods.output", "print"))
}

fn main() -> ExitCode {
    if let Err(error) = run() {
        eprintln!("{error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
