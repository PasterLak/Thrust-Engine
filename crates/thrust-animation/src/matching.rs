use crate::library::{Library, Way};
use crate::{Footage, Motion, Player, Pose, State, Step};
use thrust_asset::Skeleton;

const EVERY: f32 = 0.1;
const SUDDEN: f32 = 0.35;
const LOYALTY: f32 = 0.92;
const NEAR: usize = 6;

pub struct Matcher {
    player: Player,
    waited: f32,
    last: Option<Way>,
    pub fade: f32,
    pub changes: u32,
}

fn sudden(way: &Way, last: &Way) -> bool {
    let places = way.places[2].distance(last.places[2]);
    let facings = way.facings[2].distance(last.facings[2]);
    places.max(facings) > SUDDEN
}

impl Matcher {
    pub fn new(skeleton: &Skeleton, library: &Library, root: usize) -> Self {
        let state = |shot: crate::Shot| State {
            motion: Motion::Clip(shot.clip),
            speed: 1.0,
            looped: shot.looped,
        };
        let states = library.shots().map(state).collect();
        Self {
            player: Player::new(skeleton, states, Vec::new(), Some(root)),
            waited: EVERY,
            last: None,
            fade: 0.25,
            changes: 0,
        }
    }

    pub fn playing(&self) -> (usize, f32) {
        (self.player.state(), self.player.phase())
    }

    pub fn planted(&self, library: &Library) -> [f32; 2] {
        let frame = library.frame(self.player.state(), self.player.phase());
        library.planted(frame).map(f32::from)
    }

    pub fn advance(
        &mut self,
        skeleton: &Skeleton,
        clips: &[impl Footage],
        library: &Library,
        way: &Way,
        delta: f32,
        pose: &mut Pose,
    ) -> Step {
        self.waited += delta;
        let turned = self.last.is_none_or(|last| sudden(way, &last));
        if turned || self.waited >= EVERY {
            self.search(library, way);
        }
        let step = self.player.advance(skeleton, clips, delta, pose, |_| {});
        if step.ended {
            self.waited = EVERY;
        }
        step
    }

    fn search(&mut self, library: &Library, way: &Way) {
        self.waited = 0.0;
        let begins = self.last.replace(*way).is_none();
        let (take, phase) = self.playing();
        let now = library.frame(take, phase);
        let query = library.query(now, way);
        let over = begins || phase >= 1.0;
        let kept = if over {
            f32::MAX
        } else {
            library.cost(&query, now) * LOYALTY
        };
        let (_, found) = library.nearest(&query, (kept, now));
        let (next, start) = library.place(found);
        let same = next == take && found.abs_diff(now) < NEAR;
        if same && !over {
            return;
        }
        self.changes += 1;
        self.player
            .start(next, if begins { 0.0 } else { self.fade }, start);
    }
}

#[cfg(test)]
mod tests;
