use crate::device::{Device, Program};
use thrust_core::Result;
use thrust_raster::Quality;
use thrust_raster::backend::{Look, Step};
use thrust_raster::shaders;

const DIALECT: &str = include_str!("../shaders/dialect.glsl");
const PLACE_MAPS: &str = include_str!("../shaders/place.maps.glsl");
const MAPS: &str = include_str!("../shaders/maps.glsl");
const MESH_VERTEX: &str = include_str!("../shaders/mesh.vert.glsl");
const SCREEN_VERTEX: &str = include_str!("../shaders/screen.vert.glsl");
const BOARD_VERTEX: &str = include_str!("../shaders/board.vert.glsl");
const SPECK_VERTEX: &str = include_str!("../shaders/speck.vert.glsl");
const FRAGMENT: &str = include_str!("../shaders/main.frag.glsl");
const GROUND_VERTEX: &str = include_str!("../shaders/ground.vert.glsl");
const PAINT_VERTEX: &str = include_str!("../shaders/paint.vert.glsl");
const PAINT_FRAGMENT: &str = include_str!("../shaders/paint.frag.glsl");
const GLOBES: &str = "#define GLOBES\n";
const DESKTOP: &str = "#version 330 core\n";
const EMBEDDED: &str = "#version 300 es
precision highp float;
precision highp int;
precision highp sampler2D;
precision highp usampler2D;
precision highp sampler2DArrayShadow;
precision highp samplerCube;
";

pub(crate) struct Source {
    pub name: String,
    pub vertex: String,
    pub fragment: String,
}

pub(crate) struct Programs {
    solid: Vec<Program>,
    shadow: Vec<Program>,
    early: Vec<Program>,
    water: Program,
    veil: Program,
    tint: Program,
    clear: Program,
    pub paint: Program,
    pub speck: Program,
    pub ground: Program,
    pub overlay: Program,
    pub board: Program,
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
    source("canvas".into(), embedded, "", &[PAINT_VERTEX], &[PAINT_FRAGMENT])
}

pub(crate) fn sources(embedded: bool, quality: &Quality) -> Vec<Source> {
    let defines = |kind: &str, shadow: bool, look: Look| {
        format!(
            "#define {kind}\nconst bool SHADOW = {shadow};\nconst bool SKINNED = {};\nconst bool CUTOUT = {};\nconst bool NORMAL_MAP = {};\nconst bool LAYERED = {};\nconst int CASCADES = {};\nconst int SHADOW_TAPS = {};\nconst int LAMP_LAYERS = {};\nconst bool STUDIO = {};\nconst bool VEIL = {};\nconst bool SHELTER = {};\nconst bool REFLECTIONS = {};\nconst bool MIRRORS = {};\nconst bool LAMP_SHADOWS = {};\n",
            look.skinned,
            look.cutout,
            look.bumpy,
            look.layered,
            quality.shadow_cascades,
            quality.shadow_taps,
            quality.lamp_layers(),
            quality.studio,
            look.veil,
            quality.roofs && !quality.studio,
            quality.reflections > 0,
            quality.mirror_scale > 0.0,
            quality.lamp_shadows > 0
        )
    };
    let mesh = [
        DIALECT,
        shaders::BLOCKS,
        shaders::NOISE,
        PLACE_MAPS,
        shaders::PLACE,
        MESH_VERTEX,
    ];
    let screen = [SCREEN_VERTEX];
    let painted = |parts: &[&'static str]| {
        let start = [DIALECT, shaders::BLOCKS, shaders::NOISE, MAPS];
        [&start[..], parts, &[FRAGMENT]].concat()
    };
    let solid = painted(&[
        shaders::SHADE,
        shaders::STUDIO,
        shaders::LIGHT,
        shaders::LAYERS,
        shaders::REFLECT,
        shaders::SURFACE,
    ]);
    let glass = painted(&[
        shaders::SHADE,
        shaders::STUDIO,
        shaders::LIGHT,
        shaders::LAYERS,
        shaders::REFLECT,
        shaders::GLASS,
    ]);
    let speck = painted(&[shaders::SHADE, shaders::SPECK]);
    let board = painted(&[shaders::BOARD]);
    let paint = [&solid[..solid.len() - 1], &[shaders::PAINT, FRAGMENT]].concat();
    let veil = painted(&[shaders::VEIL]);
    let overlay = painted(&[]);
    let depth = painted(&[shaders::CUTOUT]);
    let water = painted(&[shaders::SHADE, shaders::LIGHT, shaders::WATER]);
    let sky = painted(&[
        shaders::SHADE,
        shaders::STUDIO,
        GLOBES,
        shaders::SPACE,
        shaders::GLOBES,
        shaders::SKY,
    ]);
    let ground = painted(&[
        shaders::SHADE,
        shaders::STUDIO,
        shaders::LIGHT,
        GLOBES,
        shaders::SPACE,
        shaders::GLOBES,
        shaders::GROUND,
    ]);
    let copy = painted(&[shaders::COPY]);
    let looks = (0..Look::COUNT).map(Look::numbered);
    let mut output = Vec::new();
    for (index, look) in looks.clone().enumerate() {
        let defines = defines("SOLID", false, look);
        output.push(source(format!("solid{index}"), embedded, &defines, &mesh, &solid));
    }
    for (name, shadow, step) in [("shadow", true, 1), ("early", false, 2)] {
        for (index, look) in looks.clone().take(Look::DEPTH_COUNT).step_by(step).enumerate() {
            let defines = defines("DEPTH_ONLY", shadow, look);
            output.push(source(
                format!("{name}{index}"),
                embedded,
                &defines,
                &mesh,
                &depth,
            ));
        }
    }
    let plain = |kind| defines(kind, false, Look::numbered(0));
    output.push(source("water".into(), embedded, &plain("WATER"), &mesh, &water));
    output.push(source("sky".into(), embedded, &plain("SKY"), &screen, &sky));
    output.push(source("copy".into(), embedded, &plain("COPY"), &screen, &copy));
    let veiled = Look {
        veil: true,
        ..Look::numbered(0)
    };
    let defines = defines("VEILS", false, veiled);
    output.push(source("veil".into(), embedded, &defines, &mesh, &veil));
    output.push(source(
        "overlay".into(),
        embedded,
        &plain("OVERLAY"),
        &screen,
        &overlay,
    ));
    output.push(source(
        "board".into(),
        embedded,
        &plain("BOARD"),
        &[BOARD_VERTEX],
        &board,
    ));
    output.push(source("tint".into(), embedded, &plain("TINT"), &mesh, &glass));
    output.push(source("glass".into(), embedded, &plain("CLEAR"), &mesh, &glass));
    output.push(source("paint".into(), embedded, &plain("PAINT"), &mesh, &paint));
    output.push(source(
        "speck".into(),
        embedded,
        &plain("SPECK"),
        &[
            DIALECT,
            shaders::BLOCKS,
            shaders::SWARM,
            shaders::FLIGHT,
            SPECK_VERTEX,
        ],
        &speck,
    ));
    let soil = [
        DIALECT,
        shaders::BLOCKS,
        shaders::NOISE,
        PLACE_MAPS,
        shaders::PLACE,
        shaders::PATCH,
        GROUND_VERTEX,
    ];
    output.push(source(
        "ground".into(),
        embedded,
        &plain("GROUND"),
        &soil,
        &ground,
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
        let (solid, shadow, early) = (
            take(Look::COUNT)?,
            take(Look::DEPTH_COUNT)?,
            take(Look::DEPTH_COUNT / 2)?,
        );
        let mut one = || {
            programs
                .next()
                .unwrap_or_else(|| Err(thrust_core::Error::new("gl.shader", "a program is missing")))
        };
        Ok(Self {
            solid,
            shadow,
            early,
            water: one()?,
            sky: one()?,
            copy: one()?,
            veil: one()?,
            overlay: one()?,
            board: one()?,
            tint: one()?,
            clear: one()?,
            paint: one()?,
            speck: one()?,
            ground: one()?,
        })
    }

    pub fn delete(self, device: &Device) {
        let single = [
            self.water,
            self.sky,
            self.copy,
            self.veil,
            self.overlay,
            self.board,
            self.tint,
            self.clear,
            self.paint,
            self.speck,
            self.ground,
        ];
        let many = self.solid.into_iter().chain(self.shadow).chain(self.early);
        for program in many.chain(single) {
            device.delete_program(program);
        }
    }

    pub fn of(&self, step: Step, look: Look) -> &Program {
        match step {
            Step::Shadow(_) | Step::LampShadow(_) => &self.shadow[look.index() % Look::DEPTH_COUNT],
            Step::Early => &self.early[usize::from(look.skinned)],
            Step::Tint => &self.tint,
            Step::Glass => &self.clear,
            _ if look.water => &self.water,
            _ if look.veil => &self.veil,
            _ => &self.solid[look.index()],
        }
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
        let studio = Quality {
            studio: true,
            ..Quality::desktop()
        };
        let roofs = Quality {
            roofs: true,
            lamp_shadows: 24,
            reflections: 256,
            mirror_scale: 0.7,
            ..Quality::desktop()
        };
        let levels = [
            ("roofs", roofs),
            ("desktop", Quality::desktop()),
            ("phone", Quality::phone()),
            ("studio", studio),
        ];
        for embedded in [false, true] {
            for (level, quality) in levels {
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
