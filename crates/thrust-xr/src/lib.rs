#![allow(unsafe_code)]

mod drawing;
mod hands;
mod headset;
mod joints;
#[cfg(feature = "gl")]
mod opengl;
mod profiles;
mod runtime;
mod session;
mod simulated;

pub use drawing::{Apart, Drawing};
pub use hands::{Hand, Side};
pub use headset::Headset;
pub use joints::{JOINTS, Joints, grip_of_palm, palm_of_grip};
pub use session::{Frame, Phase, Session};
pub use simulated::SimulatedHead;

use openxr as xr;
use thrust_core::math::{Quat, Vec3};
use thrust_core::{Error, Eye, Fov, Pose};

#[derive(Clone, Copy, Debug)]
pub struct Head {
    pub time: f32,
    pub delta: f32,
    pub eyes: [Eye; 2],
    pub hands: [Hand; 2],
}

pub(crate) fn failed(context: &'static str) -> impl FnOnce(xr::sys::Result) -> Error {
    move |result| {
        let code = match result {
            xr::sys::Result::ERROR_RUNTIME_UNAVAILABLE | xr::sys::Result::ERROR_RUNTIME_FAILURE => {
                "xr.no_runtime"
            }
            xr::sys::Result::ERROR_FORM_FACTOR_UNAVAILABLE
            | xr::sys::Result::ERROR_FORM_FACTOR_UNSUPPORTED => "xr.no_headset",
            xr::sys::Result::ERROR_SESSION_LOST | xr::sys::Result::ERROR_INSTANCE_LOST => "xr.lost",
            _ => "xr.runtime",
        };
        Error::new(code, format!("{context}: {result}"))
    }
}

pub(crate) fn pose(raw: xr::Posef) -> Pose {
    let (place, turn) = (raw.position, raw.orientation);
    Pose {
        position: Vec3::new(place.x, place.y, place.z),
        rotation: Quat::from_xyzw(turn.x, turn.y, turn.z, turn.w),
    }
}

pub(crate) fn eye(raw: &xr::sys::View) -> Eye {
    let fov = raw.fov;
    Eye {
        pose: pose(raw.pose),
        fov: Fov::from_angles([fov.angle_left, fov.angle_right, fov.angle_up, fov.angle_down]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_runtime_view_becomes_an_eye() {
        let half = std::f32::consts::FRAC_1_SQRT_2;
        let raw = xr::sys::View {
            ty: xr::sys::View::TYPE,
            next: std::ptr::null_mut(),
            pose: xr::Posef {
                orientation: xr::Quaternionf {
                    x: 0.0,
                    y: half,
                    z: 0.0,
                    w: half,
                },
                position: xr::Vector3f {
                    x: 1.0,
                    y: 1.7,
                    z: 0.0,
                },
            },
            fov: xr::Fovf {
                angle_left: -0.9,
                angle_right: 0.7,
                angle_up: 0.8,
                angle_down: -0.85,
            },
        };
        let eye = eye(&raw);
        assert!((eye.pose.forward() - Vec3::NEG_X).length() < 1e-5);
        assert!((eye.fov.left + 0.9f32.tan()).abs() < 1e-6 && eye.fov.down < 0.0);
        assert_eq!(eye.pose.position.y, 1.7);
    }

    #[test]
    fn a_missing_headset_and_a_missing_runtime_have_their_own_codes() {
        let code = |result| failed("test")(result).code;
        assert_eq!(
            code(xr::sys::Result::ERROR_FORM_FACTOR_UNAVAILABLE),
            "xr.no_headset"
        );
        assert_eq!(code(xr::sys::Result::ERROR_RUNTIME_UNAVAILABLE), "xr.no_runtime");
    }
}
