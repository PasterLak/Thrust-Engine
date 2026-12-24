use std::process::Command;

#[test]
fn a_program_with_only_opengl_builds_no_vulkan() {
    let output = Command::new(env!("CARGO"))
        .args([
            "tree",
            "--offline",
            "-p",
            "thrust-gl",
            "-e",
            "normal",
            "--prefix",
            "none",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo tree");
    assert!(output.status.success());
    let tree = String::from_utf8_lossy(&output.stdout);
    let has = |name: &str| tree.lines().any(|line| line.split(' ').next() == Some(name));
    assert!(has("glow"));
    for name in [
        "ash",
        "thrust-gpu",
        "thrust-graph",
        "thrust-shader",
        "thrust-render",
    ] {
        assert!(!has(name), "{name}");
    }
}
