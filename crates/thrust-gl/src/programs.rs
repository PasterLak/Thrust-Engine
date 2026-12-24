use crate::device::{Device, Program};
use crate::quality::Quality;
use thrust_core::Result;

const FRAME: &str = include_str!("../shaders/frame.glsl");
const SHADE: &str = include_str!("../shaders/shade.glsl");
const LIGHT: &str = include_str!("../shaders/light.glsl");
const MESH_VERTEX: &str = include_str!("../shaders/mesh.vert.glsl");
const MESH_FRAGMENT: &str = include_str!("../shaders/mesh.frag.glsl");
const SHADOW_FRAGMENT: &str = include_str!("../shaders/shadow.frag.glsl");
const WATER_FRAGMENT: &str = include_str!("../shaders/water.frag.glsl");
const SCREEN_VERTEX: &str = include_str!("../shaders/screen.vert.glsl");
const SKY_FRAGMENT: &str = include_str!("../shaders/sky.frag.glsl");
const COPY_FRAGMENT: &str = include_str!("../shaders/copy.frag.glsl");
const PAINT_VERTEX: &str = include_str!("../shaders/paint.vert.glsl");
const PAINT_FRAGMENT: &str = include_str!("../shaders/paint.frag.glsl");
const DESKTOP: &str = "#version 330 core\n";
const EMBEDDED: &str = "#version 300 es
precision highp float;
precision highp int;
precision highp sampler2D;
precision highp usampler2D;
precision highp sampler2DArrayShadow;
";

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) struct Look {
    pub water: bool,
    pub skinned: bool,
    pub cutout: bool,
    pub bumpy: bool,
}

pub(crate) struct Source {
    pub name: String,
    pub vertex: String,
    pub fragment: String,
}

pub(crate) struct Programs {
    solid: Vec<Program>,
    shadow: Vec<Program>,
    pub water: Program,
    pub sky: Program,
    pub copy: Program,
}

fn source(name: String, embedded: bool, defines: &str, vertex: &[&str], fragment: &[&str]) -> Source {
    let start = if embedded { EMBEDDED } else { DESKTOP };
    let join = |parts: &[&str]| format!("{start}{defines}{}", parts.concat());
    Source {
        name,
        vertex: join(vertex),
        fragment: join(fragment),
    }
}

pub(crate) fn paint_source(embedded: bool) -> Source {
    source("paint".into(), embedded, "", &[PAINT_VERTEX], &[PAINT_FRAGMENT])
}

pub(crate) fn sources(embedded: bool, quality: &Quality) -> Vec<Source> {
    let limits = format!(
        "#define CASCADES {}\n#define SHADOW_TAPS {}\n#define LAMP_LAYERS {}\n",
        quality.shadow_cascades,
        quality.shadow_taps,
        quality.lamp_layers()
    );
    let flags = |names: &[(&str, bool)]| {
        let chosen = names.iter().filter(|(_, on)| *on);
        chosen.fold(limits.clone(), |text, (name, _)| {
            format!("{text}#define {name}\n")
        })
    };
    let mut output = Vec::new();
    for variant in 0..8 {
        let look = [variant & 4 != 0, variant & 2 != 0, variant & 1 != 0];
        let defines = flags(&[("SKINNED", look[0]), ("CUTOUT", look[1]), ("NORMAL_MAP", look[2])]);
        output.push(source(
            format!("mesh{variant}"),
            embedded,
            &defines,
            &[FRAME, MESH_VERTEX],
            &[FRAME, SHADE, LIGHT, MESH_FRAGMENT],
        ));
    }
    for variant in 0..4 {
        let defines = flags(&[
            ("SHADOW", true),
            ("SKINNED", variant & 2 != 0),
            ("CUTOUT", variant & 1 != 0),
        ]);
        output.push(source(
            format!("shadow{variant}"),
            embedded,
            &defines,
            &[FRAME, MESH_VERTEX],
            &[SHADOW_FRAGMENT],
        ));
    }
    let lit = [FRAME, SHADE, LIGHT, WATER_FRAGMENT];
    output.push(source(
        "water".into(),
        embedded,
        &limits,
        &[FRAME, MESH_VERTEX],
        &lit,
    ));
    let sky = [FRAME, SHADE, SKY_FRAGMENT];
    output.push(source("sky".into(), embedded, &limits, &[SCREEN_VERTEX], &sky));
    output.push(source(
        "copy".into(),
        embedded,
        "",
        &[SCREEN_VERTEX],
        &[COPY_FRAGMENT],
    ));
    output
}

impl Programs {
    pub fn new(device: &Device, quality: &Quality) -> Result<Self> {
        let sources = sources(device.can.embedded, quality);
        let mut programs = sources
            .iter()
            .map(|source| device.program(&source.name, &source.vertex, &source.fragment));
        let mut take = |count: usize| programs.by_ref().take(count).collect::<Result<Vec<_>>>();
        let (solid, shadow) = (take(8)?, take(4)?);
        let mut one = || {
            programs
                .next()
                .unwrap_or_else(|| Err(thrust_core::Error::new("gl.shader", "a program is missing")))
        };
        Ok(Self {
            solid,
            shadow,
            water: one()?,
            sky: one()?,
            copy: one()?,
        })
    }

    pub fn delete(self, device: &Device) {
        let single = [self.water, self.sky, self.copy];
        for program in self.solid.into_iter().chain(self.shadow).chain(single) {
            device.delete_program(program);
        }
    }

    pub fn of(&self, look: Look) -> &Program {
        if look.water {
            return &self.water;
        }
        &self.solid[usize::from(look.skinned) * 4 + usize::from(look.cutout) * 2 + usize::from(look.bumpy)]
    }

    pub fn shadow_of(&self, look: Look) -> &Program {
        &self.shadow[usize::from(look.skinned) * 2 + usize::from(look.cutout)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::process::Command;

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
        for embedded in [false, true] {
            for (level, quality) in [("desktop", Quality::desktop()), ("phone", Quality::phone())] {
                for source in sources(embedded, &quality)
                    .into_iter()
                    .chain([paint_source(embedded)])
                {
                    let stem = format!("{}-{level}-{embedded}", source.name);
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
                }
            }
        }
        std::fs::remove_dir_all(&folder).expect("clean");
    }
}
