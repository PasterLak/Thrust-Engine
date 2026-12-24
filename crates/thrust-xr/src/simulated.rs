use crate::{Hand, Head};
use thrust_core::math::vec3;
use thrust_core::{Eye, Fov, Pose};

const EYE_DISTANCE: f32 = 0.064;
const LEFT: Fov = Fov {
    left: -1.376,
    right: 0.839,
    up: 0.966,
    down: -1.111,
};

#[derive(Clone, Debug)]
pub struct SimulatedHead {
    rate: f32,
    frame: u32,
}

impl SimulatedHead {
    pub fn new(rate: f32) -> Self {
        Self { rate, frame: 0 }
    }

    pub fn eye_size(&self) -> [u32; 2] {
        [1440, 1360]
    }

    pub fn wait(&mut self) -> Head {
        let time = self.frame as f32 / self.rate;
        self.frame += 1;
        let position = vec3((time * 0.6).sin() * 0.2, 1.6 + (time * 1.7).sin() * 0.02, 0.0);
        let ahead = vec3((time * 0.4).sin() * 0.4, (time * 0.3).sin() * 0.1 - 0.1, -1.0);
        let head = Pose::looking(position, position + ahead);
        let hand = |side: f32| {
            let pose = Pose {
                position: position + head.rotation * vec3(side * 0.2, -0.35, -0.4),
                ..head
            };
            Hand {
                grip: Some(pose),
                aim: Some(pose),
                ..Hand::default()
            }
        };
        Head {
            time,
            delta: 1.0 / self.rate,
            eyes: Eye::pair(head, EYE_DISTANCE, LEFT),
            hands: [hand(-1.0), hand(1.0)],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_frames_come_every_time_and_the_views_are_not_symmetric() {
        let run = || {
            let mut head = SimulatedHead::new(90.0);
            (0..90).map(|_| head.wait().eyes).collect::<Vec<_>>()
        };
        let frames = run();
        assert_eq!(frames, run());
        for [left, right] in frames {
            assert!(((right.pose.position - left.pose.position).length() - EYE_DISTANCE).abs() < 1e-5);
            assert!(left.fov.center()[0] < 0.0 && right.fov.center()[0] > 0.0);
        }
    }
}
