use super::Rope;
use rapier3d::prelude::RigidBodyHandle;
use thrust_core::math::Vec3;

#[derive(Clone, Default)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub struct Echoes {
    changes: Vec<(Option<RigidBodyHandle>, [Vec3; 4])>,
}

impl Echoes {
    pub fn take(
        &mut self,
        ropes: &mut [Rope],
        rope: usize,
        group: &[(u32, u32)],
        alone: bool,
        act: impl FnOnce(&mut Rope),
    ) {
        if alone {
            return act(&mut ropes[rope]);
        }
        let own = &mut ropes[rope];
        self.changes.clear();
        self.changes
            .extend(own.partners().map(|partner| (partner.handle(), partner.stand())));
        act(own);
        if self.changes.is_empty() {
            return;
        }
        for (partner, (_, stood)) in own.partners().zip(&mut self.changes) {
            let now = partner.stand();
            for (stood, now) in stood.iter_mut().zip(now) {
                *stood = now - *stood;
            }
        }
        for (_, other) in group.iter().filter(|(_, other)| *other as usize != rope) {
            for partner in ropes[*other as usize].partners() {
                for (handle, change) in &self.changes {
                    if *handle == partner.handle() {
                        partner.echo(*change);
                    }
                }
            }
        }
    }
}
