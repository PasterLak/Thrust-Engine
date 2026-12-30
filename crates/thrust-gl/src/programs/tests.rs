use super::*;

#[test]
fn looks_without_normal_maps_lie_close() {
    let looks: Vec<_> = solid_looks(false).map(Look::index).collect();
    let places = looks.iter().map(|index| index % 4 + index / 8 * 4);
    assert!(places.eq(0..looks.len()));
}
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::Command;

const CHECKERS: usize = 6;

fn found(sdk: Option<OsString>, path: Option<OsString>) -> Option<PathBuf> {
    let sdk = sdk.map(PathBuf::from);
    let sdk = sdk.iter().flat_map(|sdk| [sdk.join("Bin"), sdk.join("bin")]);
    let path = path.iter().flat_map(std::env::split_paths);
    let name = format!("glslangValidator{}", std::env::consts::EXE_SUFFIX);
    sdk.chain(path)
        .map(|folder| folder.join(&name))
        .find(|file| file.is_file())
}

fn validator() -> Option<PathBuf> {
    let found = found(std::env::var_os("VULKAN_SDK"), std::env::var_os("PATH"));
    let needed = std::env::var_os("CI").is_some() && !cfg!(windows);
    assert!(found.is_some() || !needed, "the checks need glslangValidator");
    found
}

#[test]
fn the_validator_is_found_in_the_sdk_and_in_the_path() {
    let folder = std::env::temp_dir().join(format!("thrust-gl-find-{}", std::process::id()));
    let (sdk, other) = (folder.join("sdk"), folder.join("other"));
    let name = format!("glslangValidator{}", std::env::consts::EXE_SUFFIX);
    for place in [&sdk.join("bin"), &other] {
        std::fs::create_dir_all(place).expect("folder");
        std::fs::write(place.join(&name), "").expect("file");
    }
    let path = std::env::join_paths([folder.join("nothing"), other.clone()]).ok();
    let both = found(Some(sdk.clone().into()), path.clone()).expect("found");
    assert!(both.starts_with(&sdk));
    assert_eq!(found(None, path), Some(other.join(&name)));
    assert_eq!(found(Some(folder.clone().into()), None), None);
    std::fs::remove_dir_all(&folder).expect("clean");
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
