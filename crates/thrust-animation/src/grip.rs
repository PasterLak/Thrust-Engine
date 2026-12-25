use crate::{Goal, Limb, Pose};
use thrust_asset::Skeleton;
use thrust_core::math::{Affine3A, Vec3};

const PLANTED: f32 = 0.5;
const RELEASE: f32 = 13.0;

#[derive(Clone, Copy, Debug)]
struct Hold {
    limb: Limb,
    contact: usize,
    offset: Vec3,
    place: Option<Vec3>,
    lost: bool,
}

#[derive(Clone, Debug)]
pub struct Grip {
    holds: [Hold; 2],
    pub farthest: f32,
}

impl Grip {
    pub fn new(legs: [Limb; 2], contacts: [usize; 2]) -> Self {
        let hold = |foot: usize| Hold {
            limb: legs[foot],
            contact: contacts[foot],
            offset: Vec3::ZERO,
            place: None,
            lost: false,
        };
        Self {
            holds: [hold(0), hold(1)],
            farthest: 0.22,
        }
    }

    pub fn reset(&mut self) {
        for hold in &mut self.holds {
            (hold.offset, hold.place, hold.lost) = (Vec3::ZERO, None, false);
        }
    }

    pub fn shift(&mut self, way: Vec3) {
        for place in self.holds.iter_mut().filter_map(|hold| hold.place.as_mut()) {
            *place -= way;
        }
    }
}

impl Pose {
    pub fn grip(
        &mut self,
        skeleton: &Skeleton,
        grip: &mut Grip,
        actor: &Affine3A,
        planted: [f32; 2],
        delta: f32,
    ) {
        self.place(skeleton);
        let back = actor.inverse();
        for (hold, planted) in grip.holds.iter_mut().zip(planted) {
            let animated = self.at(hold.contact);
            if planted < PLANTED {
                (hold.place, hold.lost) = (None, false);
            } else if !hold.lost {
                let place = *hold
                    .place
                    .get_or_insert(actor.transform_point3(animated + hold.offset));
                let offset = (back.transform_point3(place) - animated) * Vec3::new(1.0, 0.0, 1.0);
                hold.lost = offset.length() > grip.farthest;
                if hold.lost {
                    hold.place = None;
                } else {
                    hold.offset = offset;
                }
            }
            if hold.place.is_none() {
                hold.offset *= (-delta * RELEASE).exp();
            }
            if hold.offset.length_squared() < 1e-8 {
                continue;
            }
            let ankle = hold.limb.joints()[2];
            let goal = Goal {
                turn: Some(self.turn(skeleton, ankle)),
                ..Goal::at(self.at(ankle) + hold.offset)
            };
            self.reach(skeleton, &hold.limb, &goal);
        }
        self.place(skeleton);
    }
}
