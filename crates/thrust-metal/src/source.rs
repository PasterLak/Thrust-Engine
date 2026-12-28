use thrust_raster::shaders;

const DIALECT: &str = include_str!("../shaders/dialect.metal");
const PLACE_MAPS: &str = include_str!("../shaders/place.maps.metal");
const HOLE_MAPS: &str = include_str!("../shaders/hole.maps.metal");
const SKY_MAPS: &str = include_str!("../shaders/sky.maps.metal");
const SHADOW_MAPS: &str = include_str!("../shaders/shadow.maps.metal");
const LIGHT_MAPS: &str = include_str!("../shaders/light.maps.metal");
const SURFACE_MAPS: &str = include_str!("../shaders/surface.maps.metal");
const REFLECT_MAPS: &str = include_str!("../shaders/reflect.maps.metal");
const GLOBES_MAPS: &str = include_str!("../shaders/globes.maps.metal");
const BOARD_MAPS: &str = include_str!("../shaders/board.maps.metal");
const COPY_MAPS: &str = include_str!("../shaders/copy.maps.metal");
const FINISH_MAPS: &str = include_str!("../shaders/finish.maps.metal");
const CONTACTS_MAPS: &str = include_str!("../shaders/contacts.maps.metal");
const SPLAT_MAPS: &str = include_str!("../shaders/splat.maps.metal");
const FLOCK_MAPS: &str = include_str!("../shaders/flock.maps.metal");
const VIEWS: &str = include_str!("../shaders/views.metal");
const MESH: &str = include_str!("../shaders/mesh.metal");
const MAIN: &str = include_str!("../shaders/main.metal");
const FLOCK: &str = include_str!("../shaders/flock.metal");
const PROMISE: &str = "vec3 skyRadiance(vec3 direction, float lod);\n";

fn grouped(text: &mut String, name: &str, parts: &[&str]) {
    *text += &format!("struct {name} {{\n{}}};\n", parts.concat());
}

fn shafts() -> String {
    shaders::SHAFTS.replace(PROMISE, "")
}

fn lit() -> String {
    use shaders::{LAYERS, LIGHT, NOISE, REFLECT, SHADE, STUDIO};
    [
        SKY_MAPS,
        SHADOW_MAPS,
        LIGHT_MAPS,
        HOLE_MAPS,
        SURFACE_MAPS,
        REFLECT_MAPS,
        NOISE,
        &shafts(),
        SHADE,
        STUDIO,
        LIGHT,
        LAYERS,
        REFLECT,
    ]
    .concat()
}

fn started(switches: &str, parts: &[&str]) -> String {
    [switches, DIALECT, &parts.concat(), VIEWS].concat()
}

pub(crate) fn library_source(switches: &str) -> String {
    use shaders::{
        BLOCKS, BLOT, BOARD, COPY, CUTOUT, FINISH, GLASS, GLOBES, GROUND, LIGHT, NOISE, OCCLUSION, PAINT,
        PATCH, PLACE, SHADE, SKY, SPACE, SPLAT, STUDIO, SURFACE, VEIL, WATER,
    };
    let mut text = started(switches, &[BLOCKS, SPACE]);
    let (lit, shafts) = (lit(), shafts());
    let above = [SKY_MAPS, SHADOW_MAPS].concat();
    let around = [&above, LIGHT_MAPS].concat();
    let groups: [(&str, &[&str]); 14] = [
        ("Place", &[PLACE_MAPS, NOISE, PLACE, PATCH]),
        ("Holes", &[HOLE_MAPS, CUTOUT]),
        (
            "Sky",
            &[&above, GLOBES_MAPS, NOISE, &shafts, SHADE, STUDIO, GLOBES, SKY],
        ),
        (
            "Soil",
            &[
                &around,
                GLOBES_MAPS,
                NOISE,
                &shafts,
                SHADE,
                STUDIO,
                LIGHT,
                GLOBES,
                GROUND,
            ],
        ),
        ("Water", &[&around, NOISE, &shafts, SHADE, LIGHT, WATER]),
        ("Shading", &[&lit, SURFACE, PAINT]),
        ("Glass", &[&lit, GLASS]),
        ("Veil", &[SKY_MAPS, HOLE_MAPS, NOISE, VEIL]),
        ("Board", &[BOARD_MAPS, COPY_MAPS, BOARD]),
        ("Copy", &[COPY_MAPS, COPY]),
        ("Finish", &[FINISH_MAPS, COPY, FINISH]),
        ("Contacts", &[CONTACTS_MAPS, OCCLUSION]),
        ("Cloud", &[SPLAT_MAPS, SPLAT]),
        ("Blot", &[BLOT]),
    ];
    for (name, parts) in groups {
        grouped(&mut text, name, parts);
    }
    text + MESH + MAIN
}

pub(crate) fn flock_source(switches: &str) -> String {
    use shaders::{BLOCKS, EMBER, KINDS, NOISE, SHADE, SPECK};
    let mut text = started(switches, &[BLOCKS, KINDS]);
    grouped(&mut text, "Flock", &[FLOCK_MAPS, SPECK]);
    grouped(
        &mut text,
        "Embers",
        &[SKY_MAPS, SHADOW_MAPS, NOISE, &shafts(), SHADE, EMBER],
    );
    text + FLOCK
}

pub(crate) fn dressed_source(switches: &str, own: &str) -> String {
    use shaders::{BLOCKS, DRESS, NOISE, PATCH, PLACE, SURFACE};
    let mut text = started(&format!("#define DRESSED\n{switches}"), &[BLOCKS]);
    grouped(&mut text, "Place", &[PLACE_MAPS, NOISE, PLACE, PATCH]);
    let own = translated(own);
    let parts = [&lit(), DRESS, "#line 1\n", &own, "\n", SURFACE];
    grouped(&mut text, "Shading", &parts);
    text + MESH
}

pub(crate) fn translated(source: &str) -> String {
    let mut output = String::with_capacity(source.len() + 64);
    let mut rest = source;
    while let Some(first) = rest.chars().next() {
        let end = if first.is_ascii_digit() || is_name(first) {
            rest.find(|letter| !is_name(letter)).unwrap_or(rest.len())
        } else if rest.starts_with("//") {
            rest.find('\n').unwrap_or(rest.len())
        } else if rest.starts_with("/*") {
            rest.find("*/").map_or(rest.len(), |end| end + 2)
        } else {
            first.len_utf8()
        };
        let (word, after) = rest.split_at(end);
        rest = after;
        match word {
            "inout" | "out" => {
                let kind = after.trim_start();
                let end = kind.find(|letter| !is_name(letter)).unwrap_or(kind.len());
                output += &format!("thread {}&", &kind[..end]);
                rest = &kind[end..];
            }
            "in" | "highp" | "mediump" | "lowp" => rest = after.trim_start_matches([' ', '\t']),
            _ => output += word,
        }
    }
    output
}

fn is_name(letter: char) -> bool {
    letter.is_ascii_alphanumeric() || letter == '_'
}
