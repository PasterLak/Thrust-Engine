use thrust_raster::shaders;

const DIALECT: &str = include_str!("../shaders/dialect.metal");
const PLACE_MAPS: &str = include_str!("../shaders/place.maps.metal");
const HOLE_MAPS: &str = include_str!("../shaders/hole.maps.metal");
const SKY_MAPS: &str = include_str!("../shaders/sky.maps.metal");
const LIGHT_MAPS: &str = include_str!("../shaders/light.maps.metal");
const SURFACE_MAPS: &str = include_str!("../shaders/surface.maps.metal");
const COPY_MAPS: &str = include_str!("../shaders/copy.maps.metal");
const FLOCK_MAPS: &str = include_str!("../shaders/flock.maps.metal");
const MAIN: &str = include_str!("../shaders/main.metal");
const FLOCK: &str = include_str!("../shaders/flock.metal");

fn grouped(text: &mut String, name: &str, parts: &[&str]) {
    *text += &format!("struct {name} {{\n{}}};\n", parts.concat());
}

pub(crate) fn library_source() -> String {
    use shaders::{
        BLOCKS, COPY, CUTOUT, LAYERS, LIGHT, NOISE, PLACE, REFLECT, SHADE, SKY, STUDIO, SURFACE, WATER,
    };
    let mut text = [DIALECT, BLOCKS].concat();
    let groups: [(&str, &[&str]); 6] = [
        ("Place", &[PLACE_MAPS, NOISE, PLACE]),
        ("Holes", &[HOLE_MAPS, CUTOUT]),
        ("Sky", &[SKY_MAPS, NOISE, SHADE, STUDIO, SKY]),
        ("Water", &[SKY_MAPS, LIGHT_MAPS, NOISE, SHADE, LIGHT, WATER]),
        (
            "Shading",
            &[
                SKY_MAPS,
                LIGHT_MAPS,
                HOLE_MAPS,
                SURFACE_MAPS,
                NOISE,
                SHADE,
                STUDIO,
                LIGHT,
                LAYERS,
                REFLECT,
                SURFACE,
            ],
        ),
        ("Copy", &[COPY_MAPS, COPY]),
    ];
    for (name, parts) in groups {
        grouped(&mut text, name, parts);
    }
    text + MAIN
}

pub(crate) fn flock_source() -> String {
    use shaders::{BLOCKS, EMBER, KINDS, NOISE, SHADE, SPECK};
    let mut text = [DIALECT, BLOCKS, KINDS].concat();
    grouped(&mut text, "Flock", &[FLOCK_MAPS, SPECK]);
    grouped(&mut text, "Embers", &[SKY_MAPS, NOISE, SHADE, EMBER]);
    text + FLOCK
}
