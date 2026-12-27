use super::*;

#[test]
fn looks_without_normal_maps_lie_close() {
    let looks: Vec<_> = solid_looks(false).map(Look::index).collect();
    let places = looks.iter().map(|index| index % 4 + index / 8 * 4);
    assert!(places.eq(0..looks.len()));
}
use std::path::{Path, PathBuf};
use std::process::Command;

const CHECKERS: usize = 6;

fn validator() -> Option<PathBuf> {
    let sdk = std::env::var_os("VULKAN_SDK")?;
    ["Bin/glslangValidator.exe", "bin/glslangValidator"]
        .map(|name| Path::new(&sdk).join(name))
        .into_iter()
        .find(|path| path.is_file())
}

#[test]
fn every_shader_is_valid_for_desktop_and_embedded() {
    let Some(validator) = validator() else {
        println!("skipped, no glslangValidator");
        return;
    };
    let folder = std::env::temp_dir().join(format!("thrust-gl-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("folder");
    let studio = Quality {
        studio: true,
        ..Quality::desktop()
    };
    let roofs = Quality {
        roofs: true,
        lamp_shadows: 24,
        reflections: 256,
        mirror_scale: 0.7,
        occlusion: true,
        soft_shadows: true,
        shafts: 10,
        motion_blur: 8,
        ..Quality::desktop()
    };
    let levels = [
        ("roofs", roofs),
        ("desktop", Quality::desktop()),
        ("phone", Quality::phone()),
        ("studio", studio),
    ];
    let mut wanted = Vec::new();
    for embedded in [false, true] {
        for (level, quality) in levels {
            let own = SurfaceShader::new(
                "glow",
                "void dressSurface(inout Dress dress) { dress.glow = surface.values[0].xyz * fbm(dress.uv); }",
            );
            let own = own_sources(embedded, &quality, &own).into_iter().enumerate();
            let own = own.map(|(index, source)| Source {
                name: format!("own{index}"),
                ..source
            });
            let all = sources(embedded, &quality).into_iter();
            for source in all.chain([paint_source(embedded)]).chain(own) {
                wanted.push((format!("{}-{level}-{embedded}", source.name), source));
            }
        }
    }
    let check = |(stem, source): &(String, Source)| {
        let paths = ["vert", "frag"].map(|stage| folder.join(format!("{stem}.{stage}")));
        std::fs::write(&paths[0], &source.vertex).expect("vertex");
        std::fs::write(&paths[1], &source.fragment).expect("fragment");
        let output = Command::new(&validator)
            .arg("-l")
            .args(&paths)
            .output()
            .expect("run");
        assert!(
            output.status.success(),
            "{stem}: {}",
            String::from_utf8_lossy(&output.stdout)
        );
    };
    std::thread::scope(|scope| {
        for part in wanted.chunks(wanted.len().div_ceil(CHECKERS)) {
            scope.spawn(move || part.iter().for_each(check));
        }
    });
    std::fs::remove_dir_all(&folder).expect("clean");
}
