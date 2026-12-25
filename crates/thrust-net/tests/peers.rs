#[path = "../examples/support/ring.rs"]
#[allow(dead_code)]
mod ring;

use ring::Ring;
use thrust_core::Random;
use thrust_net::{Link, LoopLink, LoopNet, Peers, PeersDesc, PeersState, Storm, Weather};

type Peer = Peers<Storm<LoopLink>, Vec<u8>>;

struct Match {
    peers: Vec<(Peer, Ring)>,
    net: LoopNet,
    now: f64,
}

const BAD: Weather = Weather {
    delay: 0.04,
    jitter: 0.02,
    loss: 0.1,
    doubled: 0.02,
};

impl Match {
    fn new(weather: Weather, seats: usize, desc: PeersDesc) -> Self {
        let net = LoopNet::default();
        let peers = (0..seats).map(|own| {
            let link = Storm::new(net.link(), weather, own as u64 + 5);
            let places: Vec<_> = (0..seats)
                .map(|seat| (seat != own).then_some(seat as u32))
                .collect();
            let Ok(peer) = Peers::new(link, &places, desc) else {
                panic!("a peer does not start");
            };
            (peer, Ring::new(seats, own as u64 + 1))
        });
        Self {
            peers: peers.collect(),
            net: net.clone(),
            now: 0.0,
        }
    }

    fn run(&mut self, seconds: f64) {
        let end = self.now + seconds;
        while self.now < end {
            self.now += 0.004;
            for (peer, ring) in &mut self.peers {
                assert!(peer.update(self.now, ring).is_ok());
            }
        }
    }

    fn agreed(&self) -> usize {
        let sure = self.peers.iter().map(|(peer, _)| peer.sure_tick()).min();
        let sure = sure.unwrap_or(0) as usize;
        let first = &self.peers[0].1.history;
        for (_, ring) in &self.peers {
            assert!(first[1..=sure] == ring.history[1..=sure], "the games differ");
        }
        sure
    }
}

#[test]
fn games_agree_with_guesses_and_lost_packets() {
    for seats in [2, 4] {
        let mut game = Match::new(BAD, seats, PeersDesc::default());
        game.run(60.0);
        let sure = game.agreed();
        for (peer, _) in &game.peers {
            println!(
                "{seats} seats, sure {sure} of {}, {:?}",
                peer.tick(),
                peer.stats()
            );
            let stats = peer.stats();
            assert_eq!(peer.state(), PeersState::Playing);
            assert!(stats.rewinds > 100 && stats.longest <= 8 && stats.proofs > 100);
            assert!(sure > 3300 && stats.stalled < 3.0);
        }
    }
}

#[test]
fn lockstep_never_guesses() {
    let desc = PeersDesc {
        foreseen: 0,
        delay: 8,
        ..PeersDesc::default()
    };
    let mut game = Match::new(BAD, 3, desc);
    game.run(30.0);
    let sure = game.agreed();
    for (peer, _) in &game.peers {
        println!("lockstep, sure {sure}, {:?}", peer.stats());
        assert_eq!(peer.stats().rewinds, 0);
        assert!(peer.stats().proofs > 30 && sure > 1500);
    }
}

#[test]
fn clocks_come_together() {
    let mut game = Match::new(BAD, 2, PeersDesc::default());
    game.run(5.0);
    for _ in 0..5 {
        game.now += 0.004;
        let (peer, ring) = &mut game.peers[0];
        assert!(peer.update(game.now, ring).is_ok());
    }
    game.now += 0.08;
    let (peer, ring) = &mut game.peers[0];
    assert!(peer.update(game.now, ring).is_ok());
    game.run(10.0);
    let ticks = [0, 1].map(|seat| game.peers[seat].0.tick());
    assert!(ticks[0].abs_diff(ticks[1]) <= 2, "{ticks:?}");
}

#[test]
fn a_game_that_differs_is_found() {
    let mut game = Match::new(BAD, 2, PeersDesc::default());
    game.peers[1].1.spoil = Some(400);
    game.run(10.0);
    for (peer, _) in &game.peers {
        assert_eq!(peer.state(), PeersState::Split { tick: 420 });
    }
}

#[test]
fn an_end_is_noticed() {
    let desc = PeersDesc {
        patience: 1.0,
        ..PeersDesc::default()
    };
    let mut game = Match::new(Weather::default(), 2, desc);
    game.run(1.0);
    assert!(game.peers[0].0.leave().is_ok());
    game.run(0.1);
    assert_eq!(game.peers[1].0.state(), PeersState::Left { seat: 0 });
    let mut game = Match::new(Weather::default(), 2, desc);
    game.run(1.0);
    game.peers.pop();
    game.run(1.2);
    assert_eq!(game.peers[0].0.state(), PeersState::Left { seat: 1 });
}

#[test]
fn rubbish_does_no_harm() {
    let mut game = Match::new(BAD, 2, PeersDesc::default());
    let mut stranger = game.net.link();
    let mut random = Random::new(3);
    for _ in 0..2000 {
        let bytes: Vec<u8> = (0..random.index(300)).map(|_| random.next_u64() as u8).collect();
        assert!(stranger.send(0, &bytes).is_ok());
        let kinds = [1, 6, 7];
        let mut bytes = bytes;
        bytes.insert(0, kinds[random.index(3)]);
        assert!(game.peers[1].0.link().send(0, &bytes).is_ok());
        game.run(0.004);
    }
    game.run(5.0);
    assert!(game.agreed() > 600);
}
