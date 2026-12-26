use crate::device::{Device, Program};
use thrust_core::Result;
use thrust_raster::backend::{Look, Step};
use thrust_raster::shaders;
use thrust_raster::{Quality, SurfaceShader};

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
const FIRST: [&str; 7] = ["solid0", "solid1", "shadow0", "shadow1", "sky", "copy", "water"];
const COMPILERS: u32 = 3;
const GLOBES: &str = "#define GLOBES\n";
const FAR_SHADE: &str = "#define FAR_SHADE 0.000488\n";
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
    bumpy: bool,
    shadow: Vec<Program>,
    early: Vec<Program>,
    water: Program,
    veil: Program,
    tint: Program,
    clear: Program,
    pub paint: Program,
    pub speck: Program,
    pub trail: Program,
    pub speck_cast: Program,
    pub ground: Program,
    pub ground_cast: Program,
    pub overlay: Program,
    pub board: Program,
    pub sky: Program,
    own: Vec<[Program; 2]>,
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

fn defines(quality: &Quality, kind: &str, shadow: bool, look: Look) -> String {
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
}

fn own_sources(embedded: bool, quality: &Quality, shader: &SurfaceShader) -> [Source; 2] {
    let mesh = [
        DIALECT,
        shaders::BLOCKS,
        shaders::NOISE,
        PLACE_MAPS,
        shaders::PLACE,
        MESH_VERTEX,
    ];
    let fragment = [
        DIALECT,
        FAR_SHADE,
        shaders::BLOCKS,
        shaders::NOISE,
        MAPS,
        shaders::SHADE,
        shaders::STUDIO,
        shaders::LIGHT,
        shaders::LAYERS,
        shaders::REFLECT,
        shaders::DRESS,
        "#line 1\n",
        &shader.source,
        "\n",
        shaders::SURFACE,
        FRAGMENT,
    ];
    [false, true].map(|skinned| {
        let look = Look {
            skinned,
            cutout: true,
            bumpy: quality.normal_maps,
            layered: true,
            ..Look::numbered(0)
        };
        let defines = defines(quality, "SOLID\n#define DRESSED", false, look);
        let name = format!("surface shader {}", shader.name);
        source(name, embedded, &defines, &mesh, &fragment)
    })
}

pub(crate) fn sources(embedded: bool, quality: &Quality) -> Vec<Source> {
    let defines = |kind: &str, shadow: bool, look: Look| defines(quality, kind, shadow, look);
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
        let start = [DIALECT, FAR_SHADE, shaders::BLOCKS, shaders::NOISE, MAPS];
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
    let speck = painted(&[shaders::SHADE, shaders::EMBER]);
    let veil = painted(&[shaders::VEIL]);
    let overlay = painted(&[]);
    let depth = painted(&[shaders::CUTOUT]);
    let water = painted(&[shaders::SHADE, shaders::LIGHT, shaders::WATER]);
    let sky = painted(&[
        shaders::SHADE,
        shaders::STUDIO,
        GLOBES,
        shaders::GLOBES,
        shaders::SKY,
    ]);
    let ground = painted(&[
        shaders::SHADE,
        shaders::STUDIO,
        shaders::LIGHT,
        GLOBES,
        shaders::GLOBES,
        shaders::GROUND,
    ]);
    let copy = painted(&[shaders::COPY]);
    let looks = (0..Look::COUNT).map(Look::numbered);
    let mut output = Vec::new();
    for look in solid_looks(quality.normal_maps) {
        let index = look.index();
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
        &overlay,
    ));
    output.push(source("tint".into(), embedded, &plain("TINT"), &mesh, &glass));
    output.push(source("glass".into(), embedded, &plain("CLEAR"), &mesh, &glass));
    output.push(source("paint".into(), embedded, &plain("PAINT"), &mesh, &solid));
    let flying = [
        DIALECT,
        shaders::BLOCKS,
        shaders::KINDS,
        shaders::SPECK,
        SPECK_VERTEX,
    ];
    for (name, kind) in [
        ("speck", "SPECK"),
        ("trail", "SPECK\n#define TRAIL"),
        ("speckcast", "SPECK\n#define DEPTH_ONLY"),
    ] {
        output.push(source(name.into(), embedded, &plain(kind), &flying, &speck));
    }
    let soil = [
        DIALECT,
        shaders::BLOCKS,
        shaders::NOISE,
        PLACE_MAPS,
        shaders::PLACE,
        GROUND_VERTEX,
    ];
    output.push(source(
        "ground".into(),
        embedded,
        &plain("GROUND"),
        &soil,
        &ground,
    ));
    let bare = plain("DEPTH_ONLY\n#define BARE");
    output.push(source("groundcast".into(), embedded, &bare, &soil, &[FRAGMENT]));
    output
}

pub(crate) fn share_programs(one: &Quality, other: &Quality) -> bool {
    let defined = |quality| defines(quality, "", false, Look::numbered(0));
    one.normal_maps == other.normal_maps && defined(one) == defined(other)
}

fn own_programs(device: &Device, quality: &Quality, shader: &SurfaceShader) -> Result<[Program; 2]> {
    let [still, skinned] = own_sources(device.can.embedded, quality, shader)
        .map(|source| device.program(&source.name, source.vertex, source.fragment));
    Ok([still?, skinned?])
}

fn solid_looks(bumpy: bool) -> impl Iterator<Item = Look> {
    (0..Look::COUNT)
        .map(Look::numbered)
        .filter(move |look| bumpy || !look.bumpy)
}

fn begin(device: &Device, programs: &[Program]) -> Result<()> {
    for program in programs {
        if !device.can.starts_later || FIRST.contains(&program.name()) {
            device.start_program(program)?;
        }
    }
    if device.can.starts_later {
        return Ok(());
    }
    programs
        .iter()
        .try_for_each(|program| device.finish_program(program))
}

impl Programs {
    pub fn new(device: &Device, quality: &Quality, shaders: &[SurfaceShader]) -> Result<Self> {
        let sources = sources(device.can.embedded, quality);
        let programs: Vec<_> = sources
            .into_iter()
            .map(|source| Program::new(&source.name, source.vertex, source.fragment))
            .collect();
        device.compile_in_parallel(COMPILERS);
        begin(device, &programs)?;
        let mut programs = programs.into_iter().map(Ok);
        let mut take = |count: usize| programs.by_ref().take(count).collect::<Result<Vec<_>>>();
        let (solid, shadow, early) = (
            take(solid_looks(quality.normal_maps).count())?,
            take(Look::DEPTH_COUNT)?,
            take(Look::DEPTH_COUNT / 2)?,
        );
        let mut one = || {
            programs
                .next()
                .unwrap_or_else(|| Err(thrust_core::Error::new("gl.shader", "a program is missing")))
        };
        let own = shaders.iter().map(|shader| own_programs(device, quality, shader));
        Ok(Self {
            own: own.collect::<Result<_>>()?,
            solid,
            bumpy: quality.normal_maps,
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
            trail: one()?,
            speck_cast: one()?,
            ground: one()?,
            ground_cast: one()?,
        })
    }

    pub fn start_next(&self, device: &Device) -> Result<()> {
        let single = [
            &self.veil,
            &self.overlay,
            &self.board,
            &self.tint,
            &self.clear,
            &self.paint,
            &self.speck,
            &self.trail,
            &self.speck_cast,
            &self.ground,
        ];
        let many = self.early.iter().chain(&self.solid).chain(&self.shadow);
        match many.chain(single).find(|program| !program.is_started()) {
            Some(program) => device.start_program(program),
            None => Ok(()),
        }
    }

    pub fn add(&mut self, device: &Device, quality: &Quality, shader: &SurfaceShader) -> Result<()> {
        self.own.push(own_programs(device, quality, shader)?);
        Ok(())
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
            self.trail,
            self.speck_cast,
            self.ground,
            self.ground_cast,
        ];
        let many = self.solid.into_iter().chain(self.shadow).chain(self.early);
        let many = many.chain(self.own.into_iter().flatten());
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
            Step::Solid | Step::Paint if look.shader > 0 => {
                &self.own[usize::from(look.shader) - 1][usize::from(look.skinned)]
            }
            _ if self.bumpy => &self.solid[look.index()],
            _ => &self.solid[look.index() % 4 + look.index() / 8 * 4],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_without_normal_maps_lie_close() {
        let looks: Vec<_> = solid_looks(false).map(Look::index).collect();
        let places = looks.iter().map(|index| index % 4 + index / 8 * 4);
        assert!(places.eq(0..looks.len()));
    }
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
                let own = SurfaceShader::new(
                    "glow",
                    "void dressSurface(inout Dress dress) { dress.glow = surface.values[0].xyz * fbm(dress.uv); }",
                );
                let own = own_sources(embedded, &quality, &own).into_iter().enumerate();
                let own = own.map(|(index, source)| Source {
                    name: format!("own{index}"),
                    ..source
                });
                for source in sources(embedded, &quality)
                    .into_iter()
                    .chain([paint_source(embedded)])
                    .chain(own)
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
