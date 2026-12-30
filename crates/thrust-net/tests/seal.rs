#[path = "../examples/support/arena.rs"]
#[allow(dead_code)]
mod arena;
#[path = "../examples/support/ring.rs"]
#[allow(dead_code)]
mod ring;

use arena::{Arena, Pilot};
use ring::Ring;
use std::collections::VecDeque;
use std::time::Instant;
use thrust_core::{Random, Result};
use thrust_net::{
    Guest, GuestDesc, GuestState, Host, HostDesc, HostKeys, Link, LoopLink, LoopNet, PACKET_BYTES, Peers,
    PeersDesc, PeersState, Sealed, Storm, Trust, Weather,
};

const BAD: Weather = Weather {
    delay: 0.05,
    jitter: 0.02,
    loss: 0.1,
    doubled: 0.05,
};

struct Tap {
    link: Storm<LoopLink>,
    random: Random,
    heard: Vec<(u32, Vec<u8>)>,
    harm: bool,
}

impl Tap {
    fn new(net: &LoopNet, seed: u64, harm: bool) -> Self {
        Self {
            link: Storm::new(net.link(), BAD, seed),
            random: Random::new(seed),
            heard: Vec::new(),
            harm,
        }
    }
}

impl Link for Tap {
    type Address = u32;

    fn pass_time(&mut self, now: f64) {
        self.link.pass_time(now);
    }

    fn send(&mut self, to: u32, bytes: &[u8]) -> Result<()> {
        self.link.send(to, bytes)
    }

    fn receive(&mut self, into: &mut [u8]) -> Result<Option<(u32, usize)>> {
        if self.harm && !self.heard.is_empty() && self.random.index(4) == 0 {
            let (from, bytes) = &self.heard[self.random.index(self.heard.len())];
            into[..bytes.len()].copy_from_slice(bytes);
            if self.random.index(2) == 0 {
                into[self.random.index(bytes.len())] ^= 1 << self.random.index(8);
            }
            return Ok(Some((*from, bytes.len())));
        }
        let next = self.link.receive(into)?;
        if let Some((from, count)) = next {
            self.heard.push((from, into[..count].to_vec()));
        }
        Ok(next)
    }
}

fn keys() -> HostKeys {
    let Ok(keys) = HostKeys::random() else {
        panic!("no random keys");
    };
    keys
}

struct Match {
    host: Host<Sealed<Tap>>,
    arena: Arena,
    guest: Guest<Sealed<Tap>>,
    pilot: Pilot,
    now: f64,
}

impl Match {
    fn new(harm: bool, wrong_key: bool) -> Self {
        let net = LoopNet::default();
        let keys = keys();
        let link = Sealed::new(
            Tap::new(&net, 1, harm),
            Trust::Host {
                private: keys.private,
            },
        );
        let Ok(host) = Host::new(link, HostDesc::default()) else {
            panic!("the host does not start");
        };
        let public = if wrong_key {
            self::keys().public
        } else {
            keys.public
        };
        let link = Sealed::new(Tap::new(&net, 2, harm), Trust::Guest { host: public });
        Self {
            host,
            arena: Arena::new(20),
            guest: Guest::new(link, 0, GuestDesc::default()),
            pilot: Pilot::new(2),
            now: 0.0,
        }
    }

    fn run(&mut self, seconds: f64) {
        let end = self.now + seconds;
        while self.now < end {
            self.now += 0.004;
            assert!(self.host.update(self.now, &mut self.arena).is_ok());
            assert!(self.guest.update(self.now, &mut self.pilot).is_ok());
        }
    }
}

#[test]
fn a_match_goes_on_while_packets_are_repeated_and_changed() {
    let mut game = Match::new(true, false);
    game.run(5.0);
    game.pilot.quiet = false;
    game.run(40.0);
    let stats = game.guest.stats();
    println!(
        "{} compared, {} wrong, {stats:?}",
        game.pilot.compared, game.pilot.wrong
    );
    assert_eq!(game.guest.state(), GuestState::Playing);
    assert!(game.pilot.compared > 600 && game.pilot.wrong * 50 < game.pilot.compared);
}

#[test]
fn a_false_host_gets_no_player() {
    let mut game = Match::new(false, true);
    game.run(12.0);
    assert_eq!(game.guest.state(), GuestState::Closed);
    assert_eq!(game.host.players().count(), 0);
}

#[test]
fn nothing_readable_leaves() {
    let mut game = Match::new(false, false);
    game.run(2.0);
    let words = b"the door code is 4512 and nobody else may know it";
    assert!(game.guest.write(words).is_ok());
    game.run(2.0);
    assert!(game.arena.letters.iter().any(|(_, letter)| letter == words));
    let tap = game.host.link().inner();
    assert!(tap.heard.len() > 100);
    assert!(
        !tap.heard
            .iter()
            .any(|(_, bytes)| bytes.windows(8).any(|part| part == &words[..8]))
    );
}

#[test]
fn friends_with_one_secret_play_and_others_do_not() {
    let secrets = [Trust::random_secret(), Trust::random_secret()];
    let [Ok(secret), Ok(other)] = secrets else {
        panic!("no random secret");
    };
    for (second, meets) in [(secret, true), (other, false)] {
        let net = LoopNet::default();
        let mut peers: Vec<_> = [(secret, 0), (second, 1)]
            .into_iter()
            .map(|(secret, own)| {
                let link = Sealed::new(Tap::new(&net, own + 1, true), Trust::Circle { secret });
                let seats = [(own != 0).then_some(0), (own != 1).then_some(1)];
                let Ok(peers) = Peers::new(link, &seats, PeersDesc::default()) else {
                    panic!("a peer does not start");
                };
                (peers, Ring::new(2, own + 1))
            })
            .collect();
        for step in 1..5000 {
            for (peers, ring) in &mut peers {
                assert!(peers.update(f64::from(step) * 0.004, ring).is_ok());
            }
        }
        for (peers, _) in &peers {
            let playing = peers.state() == PeersState::Playing && peers.sure_tick() > 1000;
            assert_eq!(playing, meets, "{:?}, {} ticks", peers.state(), peers.tick());
        }
    }
}

#[test]
fn a_program_that_starts_again_is_heard_again() -> Result<()> {
    let net = LoopNet::default();
    let secret = Trust::random_secret()?;
    let mut first = Sealed::new(net.link(), Trust::Circle { secret });
    let mut second = Sealed::new(net.link(), Trust::Circle { secret });
    let mut buffer = [0; PACKET_BYTES];
    let mut now = 0.0;
    let mut talk = |first: &mut Sealed<LoopLink>, second: &mut Sealed<LoopLink>, seconds: f64| {
        let (mut heard, end) = ([0; 2], now + seconds);
        while now < end {
            now += 0.1;
            for (place, (link, other)) in [(&mut *first, 1), (&mut *second, 0)].into_iter().enumerate() {
                link.pass_time(now);
                while link.receive(&mut buffer)?.is_some() {
                    heard[place] += 1;
                }
                link.send(other, b"hello")?;
            }
        }
        Ok::<_, thrust_core::Error>(heard)
    };
    let heard = talk(&mut first, &mut second, 2.0)?;
    assert!(heard.iter().all(|count| *count > 14), "{heard:?}");
    let link = second.into_inner();
    let mut second = Sealed::new(link, Trust::Circle { secret });
    let heard = talk(&mut first, &mut second, 5.0)?;
    assert!(heard.iter().all(|count| *count > 40), "{heard:?}");
    Ok(())
}

#[test]
fn a_flood_of_strangers_is_bounded() -> Result<()> {
    let net = LoopNet::default();
    let keys = keys();
    let mut host = Sealed::new(
        net.link(),
        Trust::Host {
            private: keys.private,
        },
    );
    let mut buffer = [0; PACKET_BYTES];
    let start = Instant::now();
    for number in 0..2000u32 {
        let mut stranger = Sealed::new(net.link(), Trust::Guest { host: keys.public });
        stranger.send(0, b"")?;
        host.pass_time(f64::from(number) * 0.001);
        assert!(host.receive(&mut buffer)?.is_none());
    }
    println!("2000 strangers in {:?}", start.elapsed());
    assert!(host.answered() <= 450, "{}", host.answered());
    Ok(())
}

#[derive(Default)]
struct Crowd {
    coming: VecDeque<(u32, Vec<u8>)>,
    sent: Vec<(u32, Vec<u8>)>,
}

impl Link for Crowd {
    type Address = u32;

    fn origin(&self, address: u32) -> u64 {
        u64::from(address >> 16)
    }

    fn send(&mut self, to: u32, bytes: &[u8]) -> Result<()> {
        self.sent.push((to, bytes.to_vec()));
        Ok(())
    }

    fn receive(&mut self, into: &mut [u8]) -> Result<Option<(u32, usize)>> {
        Ok(self.coming.pop_front().map(|(from, bytes)| {
            into[..bytes.len()].copy_from_slice(&bytes);
            (from, bytes.len())
        }))
    }
}

fn joins_beside(mut flood: impl FnMut(&mut Crowd, &[(u32, Vec<u8>)], u32)) -> Result<u64> {
    const PLAYER: u32 = 7 << 16;
    let keys = keys();
    let private = keys.private;
    let mut host = Sealed::new(Crowd::default(), Trust::Host { private });
    let mut guest = Sealed::new(Crowd::default(), Trust::Guest { host: keys.public });
    let mut buffer = [0; PACKET_BYTES];
    for turn in 0..2000 {
        let now = f64::from(turn) * 0.001;
        host.pass_time(now);
        guest.pass_time(now);
        let answers = std::mem::take(&mut host.inner().sent);
        flood(host.inner(), &answers, turn);
        for (to, bytes) in answers {
            if to == PLAYER {
                guest.inner().coming.push_back((0, bytes));
            }
        }
        if turn >= 1000 {
            guest.send(0, b"hello")?;
        }
        guest.receive(&mut buffer)?;
        for (_, bytes) in std::mem::take(&mut guest.inner().sent) {
            host.inner().coming.push_back((PLAYER, bytes));
        }
        while host.receive(&mut buffer)?.is_some() {}
    }
    assert!(host.is_sealed(PLAYER) && guest.is_sealed(0));
    Ok(host.answered())
}

fn first_packet() -> Result<Vec<u8>> {
    let mut stranger = Sealed::new(Crowd::default(), Trust::Guest { host: keys().public });
    stranger.send(0, b"")?;
    Ok(stranger.inner().sent.remove(0).1)
}

#[test]
fn forged_strangers_do_not_keep_a_player_out() -> Result<()> {
    let first = first_packet()?;
    let answered = joins_beside(|crowd, _, turn| {
        for stranger in 0..40 {
            crowd
                .coming
                .push_back(((1 << 31) + turn * 40 + stranger, first.clone()));
        }
    })?;
    assert!(answered <= 460, "{answered}");
    Ok(())
}

#[test]
fn one_real_computer_with_many_ports_does_not_keep_a_player_out() -> Result<()> {
    let first = first_packet()?;
    let answered = joins_beside(|crowd, answers, turn| {
        for port in 0..20 {
            crowd
                .coming
                .push_back(((9 << 16) + turn * 20 + port, first.clone()));
        }
        for (to, bytes) in answers.iter().filter(|(_, bytes)| bytes[0] == 4) {
            if to >> 16 == 9 {
                crowd.coming.push_back((*to, [&first[..], &bytes[9..]].concat()));
            }
        }
    })?;
    assert!(answered <= 460 + 70, "{answered}");
    Ok(())
}
