use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::{env, fs};

const RICH: &[&str] = &["OCCLUSION", "SOFT_SHADOWS", "SHAFTS=SHAFT_STEPS"];
const GROUPS: [(&str, &str, &[&str]); 17] = [
    ("mesh", "mesh", &[]),
    ("mesh_bones", "mesh", &["BONES"]),
    ("surface", "surface", &[]),
    ("surface_rich", "surface", RICH),
    ("glass", "glass", &[]),
    ("glass_rich", "glass", RICH),
    ("water", "water", &[]),
    ("water_rich", "water", RICH),
    ("veil", "veil", &[]),
    ("sky", "sky", &[]),
    ("sky_rich", "sky", RICH),
    ("flock", "flock", &[]),
    ("flock_rich", "flock", RICH),
    ("screen", "screen", &["MOTION_BLUR=BLUR_STEPS"]),
    ("contacts", "contacts", &[]),
    ("splat", "splat", &[]),
    ("paint", "paint", &[]),
];

fn translate(own: &Path) -> Result<(), String> {
    let output = PathBuf::from(env::var_os("OUT_DIR").ok_or("no OUT_DIR")?);
    let compiler = thrust_shader::slangc(&own.join("../.."));
    let mut running = Vec::new();
    for (name, file, defines) in GROUPS {
        let mut command = Command::new(&compiler);
        command.arg(own.join(format!("shaders/{file}.slang")));
        command.args([
            "-target",
            "wgsl",
            "-ignore-capabilities",
            "-matrix-layout-row-major",
            "-I",
        ]);
        command.arg(own.join("../thrust-raster/shaders"));
        command.args(defines.iter().map(|define| format!("-D{define}")));
        command.arg("-o").arg(output.join(format!("{name}.wgsl")));
        command
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        let child = command.spawn();
        running.push((
            name,
            child.map_err(|error| format!("{}: {error}, set VULKAN_SDK", compiler.display()))?,
        ));
    }
    for (name, child) in running {
        let done = child.wait_with_output().map_err(|error| error.to_string())?;
        if !done.status.success() {
            return Err(format!("{name}: {}", String::from_utf8_lossy(&done.stderr)));
        }
        let path = output.join(format!("{name}.wgsl"));
        let text = fs::read_to_string(&path).map_err(|error| error.to_string())?;
        let mut short: String = text
            .lines()
            .map(|line| line.trim_start().to_owned() + "\n")
            .collect();
        if name.starts_with("mesh") {
            short = short.replace("@builtin(position)", "@invariant @builtin(position)");
        }
        fs::write(&path, short).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn main() -> ExitCode {
    println!("cargo::rerun-if-changed=shaders");
    println!("cargo::rerun-if-changed=../thrust-raster/shaders");
    println!("cargo::rerun-if-env-changed=VULKAN_SDK");
    if env::var("CARGO_CFG_TARGET_FAMILY").as_deref() != Ok("wasm") {
        return ExitCode::SUCCESS;
    }
    let own = env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .unwrap_or_default();
    match translate(&own) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            println!("cargo::error={}", error.replace('\n', " "));
            ExitCode::FAILURE
        }
    }
}
