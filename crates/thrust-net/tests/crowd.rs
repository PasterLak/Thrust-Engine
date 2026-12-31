use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Instant;
use thrust_core::Random;
use thrust_net::{
    Authority, Event, Forecast, Guest, GuestDesc, Host, HostDesc, LoopNet, Need, Quantum, Recorder,
    Relevance, RelevanceDesc, Replay, ReplayDesc, Shot, Storm, Weather, put_signed,
};

const PLAYERS: u8 = 200;
const SIDE: f32 = 600.0;
const NEAR: f32 = 15.0;
const REACH: f32 = 400.0;
const PLACE: Quantum = Quantum(0.01);
const BODY: u8 = 1;

struct Crowd {
    places: Vec<[f32; 2]>,
    speeds: Vec<[f32; 2]>,
    relevance: Relevance,
    spent: f64,
}

impl Crowd {
    fn new() -> Self {
        let mut random = Random::new(5);
        let mut pair = |scale: f32| [0; 2].map(|_| (random.unit() - 0.5) * scale);
        Self {
            places: (0..PLAYERS).map(|_| pair(SIDE)).collect(),
            speeds: (0..PLAYERS).map(|_| pair(12.0)).collect(),
            relevance: Relevance::new(RelevanceDesc {
                players: PLAYERS,
                ..RelevanceDesc::default()
            }),
            spent: 0.0,
        }
    }

    fn distance(&self, one: usize, other: usize) -> f32 {
        let [a, b] = [self.places[one], self.places[other]];
        (a[0] - b[0]).hypot(a[1] - b[1])
    }
}

impl Authority for Crowd {
    fn join(&mut self, player: u8) {
        self.relevance.forget(player);
    }

    fn leave(&mut self, _: u8) {}

    fn command(&mut self, _: u8, _: &[u8]) {}

    fn step(&mut self, _: u32) {
        for (place, speed) in self.places.iter_mut().zip(&mut self.speeds) {
            for (place, speed) in place.iter_mut().zip(speed) {
                *place += *speed / 60.0;
                if place.abs() > SIDE * 0.5 {
                    *speed = -*speed;
                }
            }
        }
    }

    fn show(&mut self, player: u8, shot: &mut Shot) {
        let start = Instant::now();
        let mut relevance = std::mem::replace(&mut self.relevance, Relevance::new(RelevanceDesc::default()));
        let own = usize::from(player);
        let needs = (0..usize::from(PLAYERS)).map(|other| {
            if other == own {
                return Need {
                    id: other as u32,
                    urgency: Need::ALWAYS,
                };
            }
            Need::by_distance(other as u32, self.distance(own, other), NEAR, REACH)
        });
        relevance.show(player, shot, needs, |id, out| {
            let place = self.places[id as usize];
            place
                .iter()
                .for_each(|side| put_signed(out, PLACE.code(*side) + (1 << 20)));
            out.extend([id as u8; 8]);
            BODY
        });
        self.relevance = relevance;
        self.spent += start.elapsed().as_secs_f64();
    }
}

#[derive(Default)]
struct Watcher;

impl Forecast for Watcher {
    fn command(&mut self, _: u32, _: &mut Vec<u8>) {}
    fn restore(&mut self, _: u8, _: &Shot) {}
    fn step(&mut self, _: u32, _: &[u8]) {}
}

fn place(bytes: &[u8]) -> Option<[f32; 2]> {
    let mut input = thrust_net::Reader::new(bytes);
    let mut side = || {
        input
            .signed()
            .ok()
            .map(|code| PLACE.value(code.saturating_sub(1 << 20)))
    };
    Some([side()?, side()?])
}

#[test]
fn two_hundred_players_stay_in_the_packet_limit() {
    let weather = Weather {
        delay: 0.05,
        jitter: 0.01,
        loss: 0.03,
        doubled: 0.0,
    };
    let net = LoopNet::default();
    let desc = HostDesc {
        players: PLAYERS,
        ..HostDesc::default()
    };
    let Ok(mut host) = Host::new(Storm::new(net.link(), weather, 1), desc) else {
        panic!("the host does not start");
    };
    let mut crowd = Crowd::new();
    let guest = |seed: u8| {
        Guest::new(
            Storm::new(net.link(), weather, u64::from(seed) + 2),
            0,
            GuestDesc::default(),
        )
    };
    let mut guests: Vec<_> = (0..PLAYERS).map(guest).collect();
    let mut now = 0.0;
    while now < 8.0 {
        now += 1.0 / 60.0;
        assert!(host.update(now, &mut crowd).is_ok());
        for guest in &mut guests {
            assert!(guest.update(now, &mut Watcher).is_ok());
        }
    }
    assert_eq!(host.players().count(), usize::from(PLAYERS));
    let (mut near, mut far) = ((0.0, 0), (0.0, 0));
    for guest in &guests {
        let own = usize::from(guest.player().unwrap_or(0));
        let Some((_, shot, _)) = guest.seen() else {
            panic!("nothing is seen");
        };
        for record in shot.records() {
            let other = record.id as usize;
            let Some(seen) = place(record.bytes) else {
                panic!("a record is damaged");
            };
            let real = crowd.places[other];
            let error = (seen[0] - real[0]).hypot(seen[1] - real[1]);
            let distance = crowd.distance(own, other);
            let sum = if distance < 60.0 { &mut near } else { &mut far };
            *sum = (sum.0 + error, sum.1 + 1);
        }
    }
    let mut bytes = 0;
    for player in host.players() {
        let stats = host.stats(player).unwrap_or_default();
        assert_eq!(stats.oversized, 0);
        bytes += stats.sent_bytes;
    }
    let rate = bytes as f64 / f64::from(PLAYERS) / now / 1000.0;
    let mean = |(sum, count): (f32, i32)| sum / count.max(1) as f32;
    let shows = now * 20.0 * f64::from(PLAYERS);
    println!(
        "{rate:.1} KB/s for a player, off by {:.2} m near and {:.2} m far of {} and {}, {:.1} us a choice",
        mean(near),
        mean(far),
        near.1,
        far.1,
        crowd.spent / shows * 1e6
    );
    assert!(rate < 80.0);
    assert!(mean(near) < 1.5 && near.1 > 200 && far.1 > 5000);
}

#[test]
fn hidden_things_leave_and_everything_comes_in_turn() {
    let mut relevance = Relevance::new(RelevanceDesc {
        players: 1,
        bytes: 60,
    });
    let mut stamps = [0u8; 40];
    for turn in 1..=60u8 {
        let mut shot = Shot::default();
        shot.clear(u32::from(turn));
        let needs = (0..40).filter(|id| turn < 50 || *id != 7);
        let needs = needs.map(|id| Need { id, urgency: 1.0 });
        relevance.show(0, &mut shot, needs, |_, out| {
            out.extend([turn; 4]);
            BODY
        });
        for record in shot.records() {
            stamps[record.id as usize] = record.bytes[0];
        }
        let shown = shot.records().any(|record| record.id == 7);
        assert!(turn < 50 || !shown);
    }
    stamps[7] = 60;
    assert!(stamps.iter().all(|stamp| *stamp > 50), "{stamps:?}");
}

struct Marbles {
    places: Vec<i64>,
}

impl Marbles {
    fn step(&mut self, commands: &[(u8, u8)]) {
        for (seat, push) in commands {
            self.places[usize::from(*seat)] += i64::from(*push);
        }
        for index in 1..self.places.len() {
            self.places[index] = self.places[index].wrapping_mul(31) ^ self.places[index - 1];
        }
    }

    fn hash(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.places.hash(&mut hasher);
        hasher.finish()
    }

    fn shot(&self, tick: u32) -> Shot {
        let mut shot = Shot::default();
        shot.clear(tick);
        for (id, place) in self.places.iter().enumerate().rev() {
            if !(tick as usize + id).is_multiple_of(9) {
                shot.put(id as u32, BODY, &place.to_le_bytes());
            }
        }
        shot
    }
}

type Records = Vec<(u32, Vec<u8>)>;

fn recorded() -> (Vec<u8>, Vec<Records>) {
    let mut random = Random::new(8);
    let mut game = Marbles {
        places: (0..12).collect(),
    };
    let mut recorder = Recorder::new(&ReplayDesc {
        protocol: 7,
        whole_every: 10,
        info: b"twelve",
        ..ReplayDesc::default()
    });
    let mut truth = Vec::new();
    let mut file = Vec::new();
    for tick in 1..=300 {
        let commands: Vec<_> = (0..3).map(|seat| (seat, random.index(200) as u8)).collect();
        for (seat, push) in &commands {
            recorder.command(tick, *seat, &[*push]);
        }
        game.step(&commands);
        if tick % 20 == 0 {
            recorder.hash(tick, game.hash());
        }
        if tick % 3 == 0 {
            let shot = game.shot(tick);
            recorder.shot(&shot);
            let mut records: Vec<_> = shot
                .records()
                .map(|record| (record.id, record.bytes.to_vec()))
                .collect();
            records.sort();
            truth.push(records);
        }
        file.extend_from_slice(recorder.bytes());
        recorder.clear_written();
    }
    (file, truth)
}

#[test]
fn a_replay_gives_the_same_hashes() {
    let (file, _) = recorded();
    let Ok(replay) = Replay::open(file) else {
        panic!("the replay does not open");
    };
    assert_eq!((replay.protocol(), replay.info()), (7, &b"twelve"[..]));
    let mut game = Marbles {
        places: (0..12).collect(),
    };
    let (mut tick, mut commands, mut checked) = (1, Vec::new(), 0);
    for event in replay.events() {
        match event {
            Event::Command {
                tick: when,
                seat,
                bytes,
            } => {
                if when != tick {
                    game.step(&commands);
                    commands.clear();
                    tick = when;
                }
                commands.push((seat, bytes[0]));
            }
            Event::Hash { tick: when, hash } => {
                assert_eq!(when, tick);
                game.step(&commands);
                commands.clear();
                tick += 1;
                assert_eq!(game.hash(), hash);
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 15);
}

#[test]
fn any_moment_of_a_replay_is_found() {
    let (file, truth) = recorded();
    let Ok(mut replay) = Replay::open(file) else {
        panic!("the replay does not open");
    };
    assert_eq!(replay.span(), Some((3, 300)));
    let mut random = Random::new(4);
    let mut moment = 0.0;
    for turn in 0..2000 {
        moment = if turn % 3 == 0 {
            f64::from(random.unit()) * 310.0
        } else {
            moment + 1.3
        };
        let Ok(Some((before, after, part))) = replay.seen(moment) else {
            panic!("nothing at {moment}");
        };
        let held = |shot: &Shot| {
            shot.records()
                .map(|record| (record.id, record.bytes.to_vec()))
                .collect::<Vec<_>>()
        };
        assert_eq!(held(before), truth[before.tick as usize / 3 - 1]);
        assert_eq!(held(after), truth[after.tick as usize / 3 - 1]);
        let shown = f64::from(before.tick) + f64::from(part) * f64::from(after.tick - before.tick);
        assert!(
            (shown - moment.clamp(3.0, 300.0)).abs() < 1e-3,
            "{shown} {moment}"
        );
    }
}

#[test]
fn a_cut_or_damaged_replay_does_no_harm() {
    let (file, _) = recorded();
    let cut = file[..file.len() * 2 / 3].to_vec();
    let Ok(mut replay) = Replay::open(cut) else {
        panic!("a cut replay does not open");
    };
    let last = replay.span().map_or(0, |span| span.1);
    assert!((150..250).contains(&last));
    assert!(replay.seen(f64::from(last)).is_ok());
    let mut random = Random::new(6);
    for _ in 0..2000 {
        let mut hurt = file.clone();
        for _ in 0..3 {
            let place = random.index(hurt.len());
            hurt[place] = random.next_u64() as u8;
        }
        if let Ok(mut replay) = Replay::open(hurt) {
            let _ = replay.seen(f64::from(random.unit()) * 300.0);
            let _ = replay.events().count();
        }
    }
}
