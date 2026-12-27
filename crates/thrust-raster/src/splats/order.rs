use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use thrust_core::math::Vec3;

const STEPS: usize = 1 << 16;
const NEAR_SHARE: f32 = 0.98;
const MARGIN: f32 = 1.25;

struct State {
    wanted: Option<Vec3>,
    order: Vec<u32>,
    fresh: bool,
    closed: bool,
}

struct Shared {
    state: Mutex<State>,
    bell: Condvar,
}

struct Pile {
    places: Vec<Vec3>,
    middle: Vec3,
    reach: f32,
    keys: Vec<u16>,
    starts: Vec<u32>,
    order: Vec<u32>,
}

pub(super) struct Sorter {
    shared: Arc<Shared>,
    pile: Option<Pile>,
    middle: Vec3,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait<'a>(&self, state: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        self.bell.wait(state).unwrap_or_else(PoisonError::into_inner)
    }

    fn hand_over(&self, order: &mut Vec<u32>) {
        let mut state = self.lock();
        std::mem::swap(&mut state.order, order);
        state.fresh = true;
        self.bell.notify_all();
    }
}

impl Pile {
    fn new(places: Vec<Vec3>) -> Self {
        let half = places.len() / 2;
        let mut line: Vec<f32> = Vec::with_capacity(places.len());
        let mut middle = Vec3::ZERO;
        for axis in 0..3 {
            line.clear();
            line.extend(places.iter().map(|place| place[axis]));
            middle[axis] = *line.select_nth_unstable_by(half, f32::total_cmp).1;
        }
        line.clear();
        line.extend(places.iter().map(|place| place.distance(middle)));
        let near = ((places.len() - 1) as f32 * NEAR_SHARE) as usize;
        let reach = *line.select_nth_unstable_by(near, f32::total_cmp).1 * MARGIN;
        Self {
            keys: vec![0; places.len()],
            starts: vec![0; STEPS + 1],
            order: vec![0; places.len()],
            places,
            middle,
            reach: reach.max(1e-6),
        }
    }

    fn sort(&mut self, way: Vec3) {
        let last = (STEPS - 1) as f32;
        let (scale, middle) = (last * 0.5 / self.reach, self.middle.dot(way));
        self.starts.fill(0);
        for (key, place) in self.keys.iter_mut().zip(&self.places) {
            *key = ((middle - place.dot(way)) * scale + last * 0.5).clamp(0.0, last) as u16;
            self.starts[usize::from(*key) + 1] += 1;
        }
        let mut sum = 0;
        for start in &mut self.starts {
            sum += *start;
            *start = sum;
        }
        for (index, key) in self.keys.iter().enumerate() {
            let start = &mut self.starts[usize::from(*key)];
            self.order[*start as usize] = index as u32;
            *start += 1;
        }
    }
}

fn work(shared: &Shared, mut pile: Pile) {
    loop {
        let mut state = shared.lock();
        let way = loop {
            if state.closed {
                return;
            }
            if let Some(way) = state.wanted.take() {
                break way;
            }
            state = shared.wait(state);
        };
        drop(state);
        pile.sort(way);
        shared.hand_over(&mut pile.order);
    }
}

impl Sorter {
    pub fn new(places: impl Iterator<Item = Vec3>) -> Self {
        let places: Vec<_> = places.collect();
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                wanted: None,
                order: vec![0; places.len()],
                fresh: false,
                closed: false,
            }),
            bell: Condvar::new(),
        });
        let pile = Pile::new(places);
        let middle = pile.middle;
        let hand = Arc::new(Mutex::new(Some(pile)));
        let (given, own) = (hand.clone(), shared.clone());
        let started = std::thread::Builder::new().name("splats".into()).spawn(move || {
            let pile = given.lock().unwrap_or_else(PoisonError::into_inner).take();
            if let Some(pile) = pile {
                work(&own, pile);
            }
        });
        let pile = match started {
            Ok(_) => None,
            Err(_) => hand.lock().unwrap_or_else(PoisonError::into_inner).take(),
        };
        Self { shared, pile, middle }
    }

    pub fn middle(&self) -> Vec3 {
        self.middle
    }

    pub fn ask(&mut self, way: Vec3) {
        if let Some(pile) = &mut self.pile {
            pile.sort(way);
            self.shared.hand_over(&mut pile.order);
            return;
        }
        self.shared.lock().wanted = Some(way);
        self.shared.bell.notify_all();
    }

    pub fn take<R>(&self, wait: bool, send: impl FnOnce(&[u32]) -> R) -> Option<R> {
        let mut state = self.shared.lock();
        while wait && !state.fresh {
            state = self.shared.wait(state);
        }
        let fresh = std::mem::take(&mut state.fresh);
        fresh.then(|| send(&state.order))
    }
}

impl Drop for Sorter {
    fn drop(&mut self) {
        self.shared.lock().closed = true;
        self.shared.bell.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn far_splats_come_first_and_every_one_once() {
        let places: Vec<_> = (0..500u32)
            .map(|index| Vec3::new(0.0, 0.0, (index * 77 % 500) as f32))
            .collect();
        let mut sorter = Sorter::new(places.iter().copied());
        for way in [Vec3::Z, Vec3::NEG_Z] {
            sorter.ask(way);
            let order = sorter.take(true, <[u32]>::to_vec).unwrap();
            let depths: Vec<_> = order
                .iter()
                .map(|index| places[*index as usize].dot(way))
                .collect();
            assert!(depths.is_sorted_by(|a, b| a >= b));
            let mut all = order;
            all.sort_unstable();
            assert!(all.into_iter().eq(0..500));
        }
        assert!(sorter.take(false, |_| ()).is_none());
    }

    #[test]
    fn stray_splats_do_not_spoil_the_order_of_the_others() {
        let mut places: Vec<_> = (0..1000).map(|index| Vec3::X * index as f32 * 0.001).collect();
        places.push(Vec3::X * 1e7);
        let mut pile = Pile::new(places);
        pile.sort(Vec3::X);
        assert_eq!(pile.order[0], 1000);
        assert!(pile.order[1..].is_sorted_by(|a, b| a > b));
    }
}
