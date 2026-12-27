#[path = "../examples/support/arena.rs"]
mod arena;

use arena::{Arena, Body, Pilot};
use thrust_core::Random;
use thrust_net::{
    Guest, GuestDesc, GuestState, Host, HostDesc, Link, LoopLink, LoopNet, PACKET_BYTES, Storm, Weather,
};

type Stormy = Storm<LoopLink>;

struct Match {
    host: Host<Stormy>,
    arena: Arena,
    guests: Vec<(Guest<Stormy>, Pilot)>,
    net: LoopNet,
    now: f64,
}

const BAD: Weather = Weather {
    delay: 0.1,
    jitter: 0.02,
    loss: 0.05,
    doubled: 0.02,
};

impl Match {
    fn new(weather: Weather, guests: u64, walkers: usize, desc: HostDesc) -> Self {
        let net = LoopNet::default();
        let Ok(host) = Host::new(Storm::new(net.link(), weather, 77), desc) else {
            panic!("the host does not start");
        };
        let guest = |seed: u64| {
            let link = Storm::new(net.link(), weather, seed);
            (Guest::new(link, 0, GuestDesc::default()), Pilot::new(seed))
        };
        Self {
            host,
            arena: Arena::new(walkers),
            guests: (1..=guests).map(guest).collect(),
            net,
            now: 0.0,
        }
    }

    fn run(&mut self, seconds: f64) {
        let end = self.now + seconds;
        while self.now < end {
            self.now += 0.004;
            assert!(self.host.update(self.now, &mut self.arena).is_ok());
            for (guest, pilot) in &mut self.guests {
                assert!(guest.update(self.now, pilot).is_ok());
            }
        }
    }
}

#[test]
fn a_player_stays_in_step_with_long_ways_and_lost_packets() {
    let mut game = Match::new(BAD, 2, 40, HostDesc::default());
    game.run(5.0);
    game.guests.iter_mut().for_each(|(_, pilot)| pilot.quiet = false);
    game.run(60.0);
    for (guest, pilot) in &game.guests {
        let stats = guest.stats();
        println!(
            "{} compared, {} wrong, worst {}, {stats:?}",
            pilot.compared, pilot.wrong, pilot.worst
        );
        assert!(pilot.compared > 1000 && stats.clock_resets == 1);
        assert!(pilot.wrong * 100 < pilot.compared && pilot.worst < 0.1);
        let ahead = guest.tick() - game.host.tick();
        assert!((6..14).contains(&ahead), "{ahead} ticks ahead");
    }
    for player in game.host.players() {
        println!("{:?}", game.host.stats(player));
    }
}

#[test]
fn others_are_seen_moving_evenly() {
    let mut game = Match::new(BAD, 2, 0, HostDesc::default());
    game.run(5.0);
    let mut last: Option<Body> = None;
    let mut worst = 0.0f32;
    for _ in 0..2000 {
        game.run(0.004);
        let Some((before, after, part)) = game.guests[0].0.seen() else {
            panic!("nothing is seen");
        };
        let other = u32::from(1 - game.guests[0].0.player().unwrap_or(0));
        let (Some(a), Some(b)) = (Body::read(before, other), Body::read(after, other)) else {
            panic!("the other player is not seen");
        };
        let place = a.place.lerp(b.place, part);
        if let Some(last) = last {
            worst = worst.max(last.place.distance(place));
        }
        last = Some(Body { place, ..a });
    }
    assert!(worst < 0.12, "a jump of {worst}");
}

#[test]
fn letters_arrive_once_and_in_order() {
    let weather = Weather { loss: 0.25, ..BAD };
    let mut game = Match::new(weather, 1, 40, HostDesc::default());
    game.run(3.0);
    let letter = |number: usize| vec![number as u8; 1 + number * 97 % 3000];
    for number in 0..60 {
        assert!(game.guests[0].0.write(&letter(number)).is_ok());
        assert!(game.host.write(0, &letter(number)).is_ok());
        game.run(0.5);
    }
    game.run(5.0);
    let expected: Vec<Vec<u8>> = (0..60).map(letter).collect();
    assert!(game.guests[0].1.letters == expected);
    assert!(game.arena.letters.iter().map(|(_, bytes)| bytes).eq(&expected));
}

#[test]
fn murmurs_are_quick_and_may_get_lost() {
    let mut game = Match::new(BAD, 2, 40, HostDesc::default());
    game.run(3.0);
    for number in 0..200u8 {
        assert!(game.guests[0].0.murmur(&[number; 80]).is_ok());
        game.run(0.02);
        for (player, bytes) in std::mem::take(&mut game.arena.murmurs) {
            assert!(game.host.murmur(1 - player, &bytes).is_ok());
        }
    }
    game.run(0.3);
    assert!(game.guests[0].0.murmur(&[0; 1025]).is_err());
    let heard = &game.guests[1].1.murmurs;
    let mut known = [false; 200];
    heard.iter().for_each(|bytes| known[usize::from(bytes[0])] = true);
    let count = known.iter().filter(|known| **known).count();
    assert!((165..198).contains(&count), "{count}");
    assert!(heard.iter().all(|bytes| bytes.len() == 80) && game.guests[0].1.murmurs.is_empty());
}

#[test]
fn players_come_and_go() {
    let desc = HostDesc {
        players: 2,
        patience: 2.0,
        ..HostDesc::default()
    };
    let mut game = Match::new(Weather::default(), 3, 0, desc);
    game.run(1.0);
    let states: Vec<GuestState> = game.guests.iter().map(|(guest, _)| guest.state()).collect();
    assert_eq!(
        states
            .iter()
            .filter(|state| **state == GuestState::Playing)
            .count(),
        2
    );
    assert_eq!(
        states
            .iter()
            .filter(|state| **state == GuestState::Refused)
            .count(),
        1
    );
    game.guests
        .retain(|(guest, _)| guest.state() == GuestState::Playing);
    assert!(game.guests[0].0.leave().is_ok());
    game.run(0.5);
    assert_eq!((game.host.players().count(), game.arena.left), (1, 1));
    game.guests.clear();
    game.run(3.0);
    assert_eq!((game.host.players().count(), game.arena.left), (0, 2));
}

#[test]
fn a_player_with_another_version_is_told_so() {
    let desc = HostDesc {
        protocol: 7,
        ..HostDesc::default()
    };
    let mut game = Match::new(BAD, 1, 0, desc);
    game.run(2.0);
    assert_eq!(game.guests[0].0.state(), GuestState::OtherVersion(7));
    assert_eq!(game.arena.joined, 0);
}

#[test]
fn a_flood_of_rubbish_changes_nothing() {
    let mut game = Match::new(BAD, 1, 10, HostDesc::default());
    game.run(3.0);
    let mut foe = game.net.link();
    let mut random = Random::new(4);
    let mut packet = [0; PACKET_BYTES];
    for _ in 0..3000 {
        game.run(0.004);
        for _ in 0..5 {
            let count = random.index(PACKET_BYTES);
            packet[..count].fill_with(|| random.next_u64() as u8);
            packet[0] = random.index(10) as u8;
            let to = random.index(2) as u32;
            assert!(foe.send(to, &packet[..count]).is_ok());
        }
    }
    assert_eq!((game.arena.joined, game.arena.left), (1, 0));
    assert_eq!(game.guests[0].0.state(), GuestState::Playing);
}

#[test]
fn a_push_by_the_server_corrects_the_player() {
    let mut game = Match::new(BAD, 1, 0, HostDesc::default());
    game.run(5.0);
    game.guests[0].1.quiet = false;
    let player = usize::from(game.guests[0].0.player().unwrap_or(0));
    if let Some(body) = &mut game.arena.bodies[player] {
        body.place = Body::default().place - 15.0;
    }
    game.run(1.0);
    let pilot = &game.guests[0].1;
    assert!(
        pilot.wrong > 0 && pilot.wrong < 12 && pilot.worst > 1.0,
        "{} {}",
        pilot.wrong,
        pilot.worst
    );
    game.guests[0].1.wrong = 0;
    game.run(5.0);
    assert_eq!(game.guests[0].1.wrong, 0);
}
