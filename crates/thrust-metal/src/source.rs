use thrust_raster::shaders;

const DIALECT: &str = include_str!("../shaders/dialect.metal");
const PLACE_MAPS: &str = include_str!("../shaders/place.maps.metal");
const HOLE_MAPS: &str = include_str!("../shaders/hole.maps.metal");
const SKY_MAPS: &str = include_str!("../shaders/sky.maps.metal");
const LIGHT_MAPS: &str = include_str!("../shaders/light.maps.metal");
const SURFACE_MAPS: &str = include_str!("../shaders/surface.maps.metal");
const REFLECT_MAPS: &str = include_str!("../shaders/reflect.maps.metal");
const GLOBES_MAPS: &str = include_str!("../shaders/globes.maps.metal");
const BOARD_MAPS: &str = include_str!("../shaders/board.maps.metal");
const COPY_MAPS: &str = include_str!("../shaders/copy.maps.metal");
const FLOCK_MAPS: &str = include_str!("../shaders/flock.maps.metal");
const VIEWS: &str = include_str!("../shaders/views.metal");
const MAIN: &str = include_str!("../shaders/main.metal");
const FLOCK: &str = include_str!("../shaders/flock.metal");

fn grouped(text: &mut String, name: &str, parts: &[&str]) {
    *text += &format!("struct {name} {{\n{}}};\n", parts.concat());
}

pub(crate) fn library_source() -> String {
    use shaders::{
        BLOCKS, BOARD, COPY, CUTOUT, GLASS, GLOBES, GROUND, LAYERS, LIGHT, NOISE, PAINT, PATCH, PLACE,
        REFLECT, SHADE, SKY, SPACE, STUDIO, SURFACE, VEIL, WATER,
    };
    let mut text = [DIALECT, BLOCKS, SPACE, VIEWS].concat();
    let lit = [
        SKY_MAPS,
        LIGHT_MAPS,
        HOLE_MAPS,
        SURFACE_MAPS,
        REFLECT_MAPS,
        NOISE,
        SHADE,
        STUDIO,
        LIGHT,
        LAYERS,
        REFLECT,
    ]
    .concat();
    let soil = [SKY_MAPS, LIGHT_MAPS, GLOBES_MAPS, NOISE, SHADE, STUDIO, LIGHT].concat();
    let groups: [(&str, &[&str]); 10] = [
        ("Place", &[PLACE_MAPS, NOISE, PLACE, PATCH]),
        ("Holes", &[HOLE_MAPS, CUTOUT]),
        ("Sky", &[SKY_MAPS, GLOBES_MAPS, NOISE, SHADE, STUDIO, GLOBES, SKY]),
        ("Soil", &[&soil, GLOBES, GROUND]),
        ("Water", &[SKY_MAPS, LIGHT_MAPS, NOISE, SHADE, LIGHT, WATER]),
        ("Shading", &[&lit, SURFACE, PAINT]),
        ("Glass", &[&lit, GLASS]),
        ("Veil", &[SKY_MAPS, HOLE_MAPS, NOISE, VEIL]),
        ("Board", &[BOARD_MAPS, COPY_MAPS, BOARD]),
        ("Copy", &[COPY_MAPS, COPY]),
    ];
    for (name, parts) in groups {
        grouped(&mut text, name, parts);
    }
    text + MAIN
}

pub(crate) fn flock_source() -> String {
    use shaders::{BLOCKS, EMBER, KINDS, NOISE, SHADE, SPECK};
    let mut text = [DIALECT, BLOCKS, KINDS, VIEWS].concat();
    grouped(&mut text, "Flock", &[FLOCK_MAPS, SPECK]);
    grouped(&mut text, "Embers", &[SKY_MAPS, NOISE, SHADE, EMBER]);
    text + FLOCK
}
