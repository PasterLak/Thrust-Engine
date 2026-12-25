use thrust_core::math::{Affine3A, Mat3A, Quat, Vec2, Vec3, Vec3A};
use thrust_scene::Motion;

pub(crate) fn rooted(x: f32, z: f32, anchor: Vec2) -> Vec2 {
    ((Vec2::new(x, z) + anchor) * 16.0 + 0.5).floor() / 16.0
}

pub(crate) fn hash(x: f32, y: f32) -> f32 {
    let q = Vec3::new(x, y, x) * 0.1031;
    let q = q - q.floor();
    let q = q + q.dot(Vec3::new(q.y, q.z, q.x) + 33.33);
    let value = (q.x + q.y) * q.z;
    value - value.floor()
}

pub(crate) fn smooth(from: f32, to: f32, value: f32) -> f32 {
    let t = ((value - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub(crate) fn moves(motion: Motion) -> bool {
    matches!(
        motion,
        Motion::Float { .. } | Motion::Circle { .. } | Motion::Drift { .. }
    )
}

pub(crate) fn posed(base: &Affine3A, motion: Motion, time: f32, wind: f32, anchor: Vec2) -> Affine3A {
    let origin = base.translation;
    match motion {
        Motion::Float { roll } => {
            let root = rooted(origin.x, origin.z, anchor) * 1.7;
            let seed = hash(root.x, root.y);
            let strength = roll * (0.4 + wind);
            let lean = strength * (time * 1.1 + seed * 20.0).sin();
            let pitch = strength * 0.5 * (time * 0.83 + seed * 31.0).sin();
            let turn = Quat::from_rotation_z(lean) * Quat::from_rotation_x(-pitch);
            let rise = 0.05 * (time * 0.9 + seed * 11.0).sin() * (0.4 + wind);
            Affine3A {
                matrix3: Mat3A::from_quat(turn) * base.matrix3,
                translation: origin + Vec3A::Y * rise,
            }
        }
        Motion::Circle {
            radius,
            speed,
            phase,
            wing,
        } => {
            let angle = time * speed + phase;
            let outward = Vec3A::new(angle.cos(), 0.0, angle.sin());
            let wobble = 1.0 + 0.25 * (angle * 0.37 + phase * 3.0).sin();
            let height = (angle * 0.7 + phase * 5.0).sin() * 3.0;
            let forward = Vec3A::new(-angle.sin(), 0.0, angle.cos()) * speed.signum();
            let up = (Vec3A::Y - outward * 0.35).normalize();
            let right = up.cross(forward);
            let active = smooth(-0.2, 0.5, (time * 0.31 + phase * 7.0).sin());
            let flap = wing * (0.12 + active * 0.55 * (time * 7.5 + phase * 13.0).sin());
            let size = base.matrix3.x_axis.length();
            Affine3A {
                matrix3: Mat3A::from_cols(
                    (right * flap.cos() + up * flap.sin()) * size,
                    (up * flap.cos() - right * flap.sin()) * size,
                    forward * size,
                ),
                translation: origin + outward * radius * wobble + Vec3A::Y * height,
            }
        }
        Motion::Drift {
            phase,
            life,
            turn,
            wander,
        } => {
            let age = (time / life + phase).rem_euclid(1.0);
            let size = smooth(0.0, 0.7, age) * (1.0 - smooth(0.85, 1.0, age));
            let turn = time * turn * (0.4 + (phase * 37.0).rem_euclid(1.0));
            let (sin, cos) = turn.sin_cos();
            Affine3A {
                matrix3: base.matrix3 * size.max(0.01),
                translation: Vec3A::new(
                    origin.x * cos - origin.z * sin + (time * 0.21 + phase * 71.0).sin() * wander,
                    origin.y + (time * 0.19 + phase * 91.0).sin() * wander,
                    origin.x * sin + origin.z * cos + (time * 0.17 + phase * 53.0).sin() * wander,
                ),
            }
        }
        _ => *base,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_things_keep_their_size_and_stay_near() {
        let base = Affine3A::from_translation(Vec3::new(5.0, 2.0, -3.0));
        let float = Motion::Float { roll: 0.05 };
        let circle = Motion::Circle {
            radius: 10.0,
            speed: -0.4,
            phase: 0.3,
            wing: 0.0,
        };
        for step in 0..100 {
            let time = step as f32 * 0.37;
            let boat = posed(&base, float, time, 0.5, Vec2::ZERO);
            assert!((boat.matrix3.determinant() - 1.0).abs() < 1e-3);
            assert!(boat.translation.distance(base.translation) < 0.1);
            let bird = posed(&base, circle, time, 0.5, Vec2::ZERO);
            assert!((bird.matrix3.determinant() - 1.0).abs() < 1e-3);
            assert!(bird.translation.distance(base.translation) < 13.0);
        }
    }
}
