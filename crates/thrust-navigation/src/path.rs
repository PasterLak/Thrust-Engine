use crate::mesh::{Mesh, PolyId, Spot, flat};
use crate::nodes::Entry;
use crate::shape::Costs;
use thrust_core::math::{Vec2, Vec3, vec3};
use thrust_core::world::Shift;

const INSET: f32 = 0.02;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Gate {
    pub poly: PolyId,
    pub entry: Entry,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Leap {
    pub to: Spot,
    pub kind: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn {
    pub spot: Spot,
    pub leap: Option<Leap>,
}

pub struct Path {
    turns: Vec<Turn>,
    most: usize,
    pub complete: bool,
}

impl Path {
    pub fn new(most_turns: usize) -> Self {
        let most = most_turns.max(2);
        Self {
            turns: Vec::with_capacity(most),
            most,
            complete: false,
        }
    }

    pub fn clear(&mut self) {
        self.turns.clear();
        self.complete = false;
    }

    pub fn turns(&self) -> &[Turn] {
        &self.turns
    }

    pub fn length(&self) -> f32 {
        let pairs = self.turns.windows(2);
        pairs
            .map(|pair| {
                let from = pair[0].leap.map_or(pair[0].spot.place, |leap| leap.to.place);
                from.distance(pair[1].spot.place)
            })
            .sum()
    }

    pub fn shift(&mut self, shift: Shift) {
        self.turns.iter_mut().for_each(|turn| turn.shift(shift.meters()));
    }

    fn push(&mut self, turn: Turn) -> bool {
        let room = self.turns.len() < self.most;
        if room {
            self.turns.push(turn);
        }
        room
    }

    pub(crate) fn tighten(&mut self, mesh: &Mesh, costs: &Costs) {
        let mut kept = 0;
        for index in 1..self.turns.len() {
            let (from, here) = (self.turns[kept], self.turns[index]);
            let skips = from.leap.is_none()
                && here.leap.is_none()
                && self.turns.get(index + 1).is_some_and(|next| {
                    let way = mesh.trace(&from.spot, next.spot.place, costs);
                    let turns = [
                        mesh.trace(&from.spot, here.spot.place, costs),
                        mesh.trace(&here.spot, next.spot.place, costs),
                    ];
                    let level = (way.spot.place.y - next.spot.place.y).abs() < mesh.shape().step;
                    way.free && level && way.cost <= turns[0].cost + turns[1].cost + 1e-3
                });
            if !skips {
                kept += 1;
                self.turns[kept] = here;
            }
        }
        self.turns.truncate(kept + 1);
    }
}

impl Turn {
    pub(crate) fn shift(&mut self, away: Vec3) {
        self.spot.place -= away;
        if let Some(leap) = &mut self.leap {
            leap.to.place -= away;
        }
    }
}

pub(crate) fn ends(entry: &Entry, back: bool) -> Option<[Vec2; 2]> {
    let Entry::Portal {
        side,
        line,
        low,
        high,
    } = *entry
    else {
        return None;
    };
    let inset = INSET.min((high - low) * 0.5);
    let along = [low + inset, high - inset];
    let ends = along.map(|along| match side & 1 {
        0 => Vec2::new(line, along),
        _ => Vec2::new(along, line),
    });
    let swapped = (side == 1 || side == 2) != back;
    Some(if swapped { [ends[1], ends[0]] } else { ends })
}

pub(crate) fn funnel(
    from: Vec2,
    count: usize,
    gate: impl Fn(usize) -> [Vec2; 2],
    mut corner: impl FnMut(Vec2, usize) -> bool,
) {
    let turn = |a: Vec2, b: Vec2, c: Vec2| (b - a).perp_dot(c - a);
    let mut apex = from;
    let (mut low, mut high) = (from, from);
    let (mut low_at, mut high_at) = (0, 0);
    let mut index = 0;
    while index < count {
        let [next_low, next_high] = gate(index);
        if turn(apex, low, next_low) >= 0.0 {
            if low == apex || turn(apex, high, next_low) < 0.0 || high == apex {
                (low, low_at) = (next_low, index);
            } else {
                if !corner(high, high_at) {
                    return;
                }
                apex = high;
                index = high_at + 1;
                (low, high, low_at) = (apex, apex, high_at);
                continue;
            }
        }
        if turn(apex, high, next_high) <= 0.0 {
            if high == apex || turn(apex, low, next_high) > 0.0 || low == apex {
                (high, high_at) = (next_high, index);
            } else {
                if !corner(low, low_at) {
                    return;
                }
                apex = low;
                index = low_at + 1;
                (low, high, high_at) = (apex, apex, low_at);
                continue;
            }
        }
        index += 1;
    }
}

pub(crate) fn pull(mesh: &Mesh, gates: &[Gate], from: Spot, to: Spot, path: &mut Path) -> bool {
    let stand = |poly: PolyId, spot: Vec2| {
        let height = mesh.rect(poly).map_or(0.0, |rect| rect.height(spot));
        Spot {
            poly,
            place: vec3(spot.x, height, spot.y),
        }
    };
    let mut start = from;
    path.push(Turn {
        spot: from,
        leap: None,
    });
    let mut first = 1;
    loop {
        let rest = &gates[first.min(gates.len())..];
        let portals = rest
            .iter()
            .take_while(|gate| matches!(gate.entry, Entry::Portal { .. }))
            .count();
        let jump = rest.get(portals).map(|gate| (gate.poly, gate.entry));
        let last = gates[first + portals - 1].poly;
        let (end, leap) = match jump {
            Some((poly, Entry::Jump { from, to, kind })) => {
                let to = Spot { poly, place: to };
                (stand(last, flat(from)), Some(Leap { to, kind }))
            }
            _ => (to, None),
        };
        let target = flat(end.place);
        let mut room = true;
        funnel(
            flat(start.place),
            portals + 1,
            |index| {
                rest.get(index)
                    .filter(|_| index < portals)
                    .and_then(|gate| ends(&gate.entry, false))
                    .unwrap_or([target; 2])
            },
            |spot, index| {
                if index < portals {
                    room = path.push(Turn {
                        spot: stand(rest[index].poly, spot),
                        leap: None,
                    });
                }
                room
            },
        );
        if !room || !path.push(Turn { spot: end, leap }) {
            return false;
        }
        let Some(leap) = leap else {
            return true;
        };
        start = leap.to;
        first += portals + 1;
    }
}
