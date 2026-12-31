use crate::memory::{Memory, Spot};

impl Memory {
    pub(crate) fn walk(&mut self, step: [i32; 2]) {
        let mut spots = self.spots.iter().filter(|spot| spot.level == self.level);
        let Some(now) = spots.clone().find(|spot| Some(spot.id) == self.focus) else {
            self.focus = spots.next().map(|spot| spot.id);
            return;
        };
        let axis = usize::from(step[1] != 0);
        if step[axis] == 0 || axis == 0 && now.sideways {
            return;
        }
        let way = step[axis] as f32;
        let middle = |spot: &Spot| spot.place[axis] + spot.place[axis + 2] * 0.5;
        let across = |spot: &Spot| {
            let other = 1 - axis;
            let after = spot.place[other] - (now.place[other] + now.place[other + 2]);
            let before = now.place[other] - (spot.place[other] + spot.place[other + 2]);
            after.max(before).max(0.0)
        };
        let along = |spot: &Spot| (middle(spot) - middle(now)) * way;
        let ahead = spots.clone().filter(|spot| along(spot) > 1.0);
        let score = |spot: &&Spot| along(spot) + across(spot) * 3.0;
        let nearest = ahead.min_by(|a, b| score(a).total_cmp(&score(b)));
        let around = || {
            let ends = spots.filter(|_| axis == 1);
            ends.min_by(|a, b| {
                let score = |spot: &Spot| along(spot) + across(spot) * 0.01;
                score(a).total_cmp(&score(b))
            })
        };
        self.focus = nearest.or_else(around).map_or(self.focus, |spot| Some(spot.id));
    }

    pub(crate) fn next_spot(&mut self, way: i32) {
        let spots = self.spots.iter().filter(|spot| spot.level == self.level);
        let count = spots.clone().count();
        let now = spots.clone().position(|spot| Some(spot.id) == self.focus);
        let next = match now {
            _ if count == 0 => return,
            Some(now) => (now as i32 + way).rem_euclid(count as i32) as usize,
            None if way < 0 => count - 1,
            None => 0,
        };
        self.focus = spots.clone().nth(next).map(|spot| spot.id);
    }
}
