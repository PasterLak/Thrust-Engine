use super::*;

fn tile(x: f32, z: f32, size: f32, packed: f32) -> Record {
    let mut record = Record::zeroed();
    (record.rows[0][3], record.rows[2][3]) = (x, z);
    record.motion = [size, 1.5, packed, 0.0];
    record
}

#[test]
fn one_level_of_detail_covers_each_place() {
    let levels = [(8.0, 1.0), (16.0, 0.0), (32.0, 2.0)];
    for step in 0..200 {
        let eye = Vec3::new(step as f32 * 0.7 - 60.0, 2.0, step as f32 * 0.3);
        let (x, z) = ((step * 37 % 128) as f32 + 0.5, (step * 53 % 128) as f32 + 0.5);
        let shown = levels.iter().filter(|(size, packed)| {
            let center = |value: f32| ((value / size).floor() + 0.5) * size;
            chosen(&tile(center(x), center(z), *size, *packed), eye, Vec2::ZERO)
        });
        assert_eq!(shown.count(), 1, "{x} {z} from {eye}");
    }
}

#[test]
fn guiding_keeps_what_an_instance_may_show() {
    for (visibility, bits) in [
        (Visibility::Solid, SEEN | CASTS),
        (Visibility::Shadowless, SEEN),
        (Visibility::RainOnly, SEEN),
        (Visibility::Interior, 0),
        (Visibility::Veil, SEEN),
    ] {
        let state = first_state(visibility, Motion::Guided, true);
        assert_eq!(state & (SEEN | CASTS), bits, "{visibility:?}");
        let hidden = shown(state, false);
        assert_eq!(hidden & (SEEN | CASTS), 0, "{visibility:?}");
        assert_eq!(shown(hidden, true), state, "{visibility:?}");
    }
    assert_eq!(
        first_state(Visibility::Solid, Motion::Blanket { depth: 0.1 }, false),
        0
    );
}
