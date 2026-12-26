#[allow(dead_code)]
#[path = "../src/source.rs"]
mod source;

use std::path::{Path, PathBuf};
use std::process::Command;

const ANDROID: &str = "toolchains/llvm/prebuilt";

fn compiler() -> Option<PathBuf> {
    let homes = ["ANDROID_NDK_HOME", "ANDROID_NDK_ROOT"];
    let homes = homes.iter().filter_map(std::env::var_os).map(PathBuf::from);
    let sdk = std::env::var_os("ANDROID_HOME").map(PathBuf::from);
    let local = std::env::var_os("LOCALAPPDATA").map(|home| Path::new(&home).join("Android/Sdk"));
    let kits = [sdk, local].into_iter().flatten();
    let kits = kits.filter_map(|kit| std::fs::read_dir(kit.join("ndk")).ok());
    let kits = kits.flat_map(|found| found.flatten().map(|entry| entry.path()));
    let hosts = homes.chain(kits);
    let hosts = hosts.filter_map(|home| std::fs::read_dir(home.join(ANDROID)).ok());
    let hosts = hosts.flat_map(|found| found.flatten().map(|entry| entry.path()));
    let known = hosts.flat_map(|host| ["clang++.exe", "clang++"].map(|name| host.join("bin").join(name)));
    known.into_iter().find(|path| path.is_file()).or_else(|| {
        let plain = PathBuf::from("clang++");
        let answer = Command::new(&plain).arg("--version").output();
        answer
            .is_ok_and(|answer| answer.status.success())
            .then_some(plain)
    })
}

fn plain(source: &str) -> String {
    let lines = source.lines().map(|line| {
        let constant = line.split_once(" [[function_constant(");
        let named = constant.and_then(|(start, _)| start.strip_prefix("constant "));
        named.map_or(line.to_owned(), |start| format!("extern const {start};"))
    });
    lines.collect::<Vec<_>>().join("\n")
}

#[test]
fn every_library_has_valid_names_and_types() {
    let Some(compiler) = compiler() else {
        println!("skipped, no clang");
        return;
    };
    let folder = std::env::temp_dir().join(format!("thrust-metal-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    for (name, source) in [
        ("library", source::library_source()),
        ("flock", source::flock_source()),
    ] {
        let path = folder.join(format!("{name}.cpp"));
        std::fs::write(&path, plain(&source)).unwrap();
        let output = Command::new(&compiler)
            .args([
                "-std=c++17",
                "-fsyntax-only",
                "-w",
                "-nostdinc",
                "-ferror-limit=200",
            ])
            .args(["-Xclang", "-cl-single-precision-constant", "-I"])
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/metal"))
            .arg(&path)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{name}: {text}");
    }
    std::fs::remove_dir_all(&folder).unwrap();
}
