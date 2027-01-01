#[path = "../examples/support/arena.rs"]
#[allow(dead_code)]
mod arena;
#[path = "../examples/support/ring.rs"]
#[allow(dead_code)]
mod ring;

use arena::{Arena, Pilot};
use ring::Ring;
use std::collections::{HashMap, HashSet, VecDeque};
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use thrust_core::{Error, Random, Result};
use thrust_net::{
    Broker, BrokerDesc, Guest, GuestDesc, GuestState, Host, HostDesc, HostKeys, LanBeacon, LanSearch, Link,
    Peers, PeersDesc, PeersState, Reach, Rendezvous, RoomDesc, RoomState, Sealed, Storm, Trust, Way, Weather,
};

const BAD: Weather = Weather {
    delay: 0.03,
    jitter: 0.01,
    loss: 0.05,
    doubled: 0.02,
};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Open,
    Cone,
    PerTarget,
}

#[derive(Default)]
struct Router {
    ports: HashMap<(SocketAddr, Option<SocketAddr>), u16>,
    behind: HashMap<u16, SocketAddr>,
    allowed: HashSet<(u16, SocketAddr)>,
}

type Letters = VecDeque<(SocketAddr, Vec<u8>)>;

#[derive(Default)]
struct World {
    routers: HashMap<IpAddr, Router>,
    boxes: HashMap<(IpAddr, SocketAddr), Letters>,
}

#[derive(Clone, Default)]
struct Internet(Arc<Mutex<World>>);

struct Home {
    net: Internet,
    outside: IpAddr,
    inside: SocketAddr,
    kind: Kind,
}

impl Internet {
    fn world(&self) -> MutexGuard<'_, World> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn home(&self, outside: u8, inside: u8, kind: Kind) -> Home {
        let outside = IpAddr::from([80, 0, 0, outside]);
        let inside = match kind {
            Kind::Open => SocketAddr::new(outside, 7000),
            _ => SocketAddr::from(([10, 0, 0, inside], 7000)),
        };
        let mut world = self.world();
        world.routers.entry(outside).or_default();
        world.boxes.insert((outside, inside), VecDeque::new());
        Home {
            net: self.clone(),
            outside,
            inside,
            kind,
        }
    }
}

impl World {
    fn put(&mut self, home: IpAddr, inside: SocketAddr, from: SocketAddr, bytes: &[u8]) {
        if let Some(letters) = self.boxes.get_mut(&(home, inside)) {
            letters.push_back((from, bytes.to_vec()));
        }
    }
}

impl Link for Home {
    type Address = SocketAddr;

    fn send(&mut self, to: SocketAddr, bytes: &[u8]) -> Result<()> {
        let mut world = self.net.world();
        if matches!(to.ip(), IpAddr::V4(ip) if ip.is_private()) {
            world.put(self.outside, to, self.inside, bytes);
            return Ok(());
        }
        let from = if self.kind == Kind::Open {
            self.inside
        } else {
            if to.ip() == self.outside {
                return Ok(());
            }
            let Some(router) = world.routers.get_mut(&self.outside) else {
                return Ok(());
            };
            let target = (self.kind == Kind::PerTarget).then_some(to);
            let next = 40000 + router.ports.len() as u16 * 7;
            let port = *router.ports.entry((self.inside, target)).or_insert(next);
            router.behind.insert(port, self.inside);
            router.allowed.insert((port, to));
            SocketAddr::new(self.outside, port)
        };
        let router = world.routers.get(&to.ip());
        let behind = router.and_then(|router| {
            let open = router.allowed.contains(&(to.port(), from));
            router.behind.get(&to.port()).copied().filter(|_| open)
        });
        world.put(to.ip(), behind.unwrap_or(to), from, bytes);
        Ok(())
    }

    fn receive(&mut self, into: &mut [u8]) -> Result<Option<(SocketAddr, usize)>> {
        let mut world = self.net.world();
        let letters = world.boxes.get_mut(&(self.outside, self.inside));
        let next = letters.and_then(VecDeque::pop_front);
        Ok(next.map(|(from, bytes)| {
            let count = bytes.len().min(into.len());
            into[..count].copy_from_slice(&bytes[..count]);
            (from, count)
        }))
    }
}

type Meeting = Rendezvous<Storm<Home>>;

struct Scene {
    net: Internet,
    broker: Broker<Storm<Home>>,
    now: f64,
    seed: u64,
}

impl Scene {
    fn new(desc: BrokerDesc) -> Self {
        let net = Internet::default();
        let link = Storm::new(net.home(1, 0, Kind::Open), BAD, 1);
        Self {
            net,
            broker: Broker::new(link, desc),
            now: 0.0,
            seed: 1,
        }
    }

    fn player(&mut self, outside: u8, inside: u8, kind: Kind) -> Meeting {
        self.seed += 1;
        let home = self.net.home(outside, inside, kind);
        let local = Some(home.inside);
        let broker = SocketAddr::from(([80, 0, 0, 1], 7000));
        Rendezvous::new(Storm::new(home, BAD, self.seed), broker, 42, local)
    }

    fn tick(&mut self) {
        self.now += 0.004;
        assert!(self.broker.update(self.now).is_ok());
    }

    fn wait(&mut self, players: &mut [&mut Meeting], seconds: f64) {
        let mut bytes = [0; 1300];
        for _ in 0..(seconds / 0.004) as u32 {
            self.tick();
            for player in &mut *players {
                player.pass_time(self.now);
                while let Ok(Some(_)) = player.receive(&mut bytes) {}
            }
        }
    }
}

fn room(seats: u8, mesh: bool) -> RoomDesc<'static> {
    RoomDesc {
        seats,
        listed: true,
        mesh,
        info: b"a small game",
    }
}

fn way(player: &Meeting) -> Option<Way> {
    player.friends().next().map(|friend| friend.way)
}

#[test]
fn a_way_is_found_through_routers() {
    use Kind::{Cone, Open, PerTarget};
    let cases = [
        ((Open, 2), (Open, 3), true),
        ((Cone, 2), (Cone, 3), true),
        ((Cone, 2), (Open, 3), true),
        ((PerTarget, 2), (Open, 3), true),
        ((Cone, 2), (Cone, 2), true),
        ((PerTarget, 2), (Cone, 3), false),
        ((PerTarget, 2), (PerTarget, 3), false),
    ];
    for ((first, a), (second, b), direct) in cases {
        let mut scene = Scene::new(BrokerDesc::default());
        let mut one = scene.player(a, 1, first);
        let mut two = scene.player(b, 2, second);
        assert!(one.open(&room(2, false)).is_ok());
        scene.wait(&mut [&mut one, &mut two], 2.0);
        let Some(code) = one.code() else {
            panic!("no room, {:?}", one.state());
        };
        two.join(code);
        scene.wait(&mut [&mut one, &mut two], 4.0);
        assert_eq!(two.info(), b"a small game");
        for player in [&one, &two] {
            let found = matches!(way(player), Some(Way::Direct(_)));
            assert_eq!(found, direct, "{first:?} to {second:?}: {:?}", way(player));
        }
    }
}

#[test]
fn a_match_runs_directly_and_over_the_broker() -> Result<()> {
    for (kind, relayed) in [(Kind::Cone, false), (Kind::PerTarget, true)] {
        let mut scene = Scene::new(BrokerDesc::default());
        let (mut one, mut two) = (scene.player(2, 1, kind), scene.player(3, 1, kind));
        let keys = HostKeys::random()?;
        one.open(&RoomDesc {
            info: &keys.public,
            ..room(4, false)
        })?;
        scene.wait(&mut [&mut one, &mut two], 1.5);
        let Some(code) = one.code() else {
            panic!("no room");
        };
        two.join(code);
        scene.wait(&mut [&mut one, &mut two], 1.5);
        let Some(address) = two.friends().next().map(|friend| friend.address) else {
            panic!("nobody is there");
        };
        let host = two.info().try_into().unwrap_or([0; 32]);
        let private = keys.private;
        let mut host_side = Host::new(Sealed::new(one, Trust::Host { private }), HostDesc::default())?;
        let link = Sealed::new(two, Trust::Guest { host });
        let mut guest = Guest::new(link, address, GuestDesc::default());
        let (mut arena, mut pilot) = (Arena::new(100), Pilot::new(3));
        pilot.quiet = false;
        while scene.now < 40.0 {
            scene.tick();
            host_side.update(scene.now, &mut arena)?;
            guest.update(scene.now, &mut pilot)?;
        }
        println!(
            "{} compared, {} wrong, {:?}",
            pilot.compared,
            pilot.wrong,
            scene.broker.stats()
        );
        assert_eq!(guest.state(), GuestState::Playing);
        assert!(pilot.compared > 500 && pilot.wrong * 50 < pilot.compared);
        assert_eq!(scene.broker.stats().relayed_bytes > 200_000, relayed);
    }
    Ok(())
}

#[test]
fn friends_play_on_when_the_broker_is_gone() -> Result<()> {
    let mut scene = Scene::new(BrokerDesc::default());
    let mut players: Vec<_> = (0..3).map(|seat| scene.player(2 + seat, 1, Kind::Cone)).collect();
    players[0].open(&room(3, true))?;
    while scene.now < 20.0 && players.iter().any(|player| player.friends().count() < 2) {
        scene.wait(&mut players.iter_mut().collect::<Vec<_>>(), 2.0);
        if let Some(code) = players[0].code() {
            for player in &mut players[1..] {
                if player.state() == RoomState::Outside {
                    player.join(code);
                }
            }
        }
    }
    let mut peers = Vec::new();
    for player in players {
        let mut seats = [None; 3];
        for friend in player.friends() {
            seats[usize::from(friend.seat)] = Some(friend.address);
        }
        let seed = u64::from(player.seat().unwrap_or(9));
        peers.push((
            Peers::new(player, &seats, PeersDesc::default())?,
            Ring::new(3, seed),
        ));
    }
    let start = scene.now;
    while scene.now < start + 60.0 {
        if scene.now < start + 5.0 {
            scene.tick();
        }
        scene.now += 0.004;
        for (peer, ring) in &mut peers {
            peer.update(scene.now, ring)?;
        }
    }
    for (peer, _) in &peers {
        println!("{:?} {} {:?}", peer.state(), peer.sure_tick(), peer.stats());
        assert!(peer.state() == PeersState::Playing && peer.sure_tick() > 3000);
    }
    Ok(())
}

#[test]
fn rooms_are_listed_filled_and_closed() -> Result<()> {
    let mut scene = Scene::new(BrokerDesc {
        rooms: 50,
        ..BrokerDesc::default()
    });
    let mut openers: Vec<_> = (0..52).map(|n| scene.player(10 + n, 1, Kind::Cone)).collect();
    let mut late = scene.player(100, 1, Kind::Cone);
    for (place, opener) in openers.iter_mut().enumerate() {
        opener.open(&RoomDesc {
            listed: place != 0,
            ..room(2, false)
        })?;
    }
    let mut all: Vec<_> = openers.iter_mut().collect();
    all.push(&mut late);
    scene.wait(&mut all, 4.0);
    late.ask_rooms();
    let mut all: Vec<_> = openers.iter_mut().collect();
    all.push(&mut late);
    scene.wait(&mut all, 4.0);
    let inside = openers.iter().filter(|opener| opener.code().is_some()).count();
    let refused = openers
        .iter()
        .filter(|opener| opener.state() == RoomState::Refused);
    assert_eq!((inside, refused.count()), (50, 2));
    let hidden = usize::from(openers[0].code().is_some());
    assert_eq!(late.rooms().len(), 50 - hidden);
    let code = late.rooms()[0].code;
    late.join(code);
    let mut later = scene.player(101, 1, Kind::Cone);
    scene.wait(&mut [&mut late], 2.0);
    assert_eq!(late.state(), RoomState::Inside);
    later.join(code);
    scene.wait(&mut [&mut later, &mut late], 2.0);
    assert_eq!(later.state(), RoomState::Refused);
    scene.wait(&mut [&mut late], 20.0);
    assert_eq!(late.state(), RoomState::Closed);
    assert_eq!(scene.broker.stats().rooms, 0);
    Ok(())
}

#[test]
fn one_home_cannot_take_every_room() -> Result<()> {
    let mut scene = Scene::new(BrokerDesc {
        rooms_per_address: 3,
        ..BrokerDesc::default()
    });
    let mut greedy: Vec<_> = (0..6).map(|n| scene.player(10, 1 + n, Kind::Cone)).collect();
    let mut other = scene.player(11, 1, Kind::Cone);
    for opener in greedy.iter_mut().chain([&mut other]) {
        opener.open(&room(2, false))?;
    }
    let mut all: Vec<_> = greedy.iter_mut().chain([&mut other]).collect();
    scene.wait(&mut all, 4.0);
    let inside = greedy.iter().filter(|opener| opener.code().is_some());
    assert_eq!((inside.count(), other.code().is_some()), (3, true));
    Ok(())
}

#[test]
fn one_room_can_follow_another_at_once() -> Result<()> {
    for seed in 0..20 {
        let mut scene = Scene::new(BrokerDesc::default());
        scene.seed = seed * 10;
        let mut mover = scene.player(2, 1, Kind::Cone);
        let mut other = scene.player(3, 1, Kind::Cone);
        mover.open(&room(2, false))?;
        other.open(&room(2, false))?;
        scene.wait(&mut [&mut mover, &mut other], 3.0);
        let (first, wanted) = (mover.code(), other.code());
        assert!(first.is_some() && wanted.is_some() && first != wanted);
        if seed % 2 == 0 {
            mover.leave()?;
        }
        mover.open(&room(4, false))?;
        scene.wait(&mut [&mut mover, &mut other], 3.0);
        let second = mover.code();
        assert!(second.is_some() && second != first, "{seed} {:?}", mover.state());
        assert_eq!((mover.seats(), scene.broker.stats().rooms), (4, 2));
        mover.leave()?;
        mover.join(wanted.ok_or_else(|| Error::new("test", "no code"))?);
        scene.wait(&mut [&mut mover, &mut other], 3.0);
        assert_eq!(
            (mover.state(), mover.code()),
            (RoomState::Inside, wanted),
            "{seed}"
        );
    }
    Ok(())
}

#[test]
fn rubbish_does_not_stop_the_broker() {
    let mut scene = Scene::new(BrokerDesc::default());
    let mut one = scene.player(2, 1, Kind::Cone);
    let mut stranger = scene.net.home(9, 1, Kind::Open);
    let mut random = Random::new(4);
    assert!(one.open(&room(2, false)).is_ok());
    let targets = [([80, 0, 0, 1], 7000), ([80, 0, 0, 2], 40000)].map(SocketAddr::from);
    for _ in 0..3000 {
        let mut bytes: Vec<u8> = (0..random.index(400)).map(|_| random.next_u64() as u8).collect();
        bytes.insert(0, 0xE0 + random.index(16) as u8);
        assert!(stranger.send(targets[random.index(2)], &bytes).is_ok());
        scene.wait(&mut [&mut one], 0.004);
    }
    assert!(one.code().is_some());
    assert_eq!(scene.broker.stats().members, 1);
}

#[test]
fn games_on_the_same_network_are_found() -> Result<()> {
    let reach = Reach::ThisComputer;
    let open = |port| {
        Ok::<_, thrust_core::Error>(vec![
            LanBeacon::new(port, 7, 5000, b"first", reach)?,
            LanBeacon::new(port, 7, 5001, b"second", reach)?,
            LanBeacon::new(port, 8, 5002, b"another game", reach)?,
        ])
    };
    let start = std::process::id() % 1000;
    let mut ports = (0..50).map(|step| 20000 + ((start + step * 97) % 1000) as u16 * 4);
    let (port, mut beacons) = ports
        .find_map(|port| open(port).ok().map(|beacons| (port, beacons)))
        .expect("four free ports in a row");
    let mut search = LanSearch::new(port, 7, reach)?;
    let mut now = 0.0;
    let mut run = |beacons: &mut [LanBeacon], search: &mut LanSearch| {
        for _ in 0..50 {
            now += 0.1;
            search.update(now)?;
            for beacon in &mut *beacons {
                beacon.update()?;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        Ok::<_, thrust_core::Error>(())
    };
    run(&mut beacons, &mut search)?;
    let mut found: Vec<_> = search
        .games()
        .iter()
        .map(|game| (game.address.port(), &game.info[..]))
        .collect();
    found.sort_unstable();
    assert_eq!(found, [(5000, &b"first"[..]), (5001, &b"second"[..])]);
    beacons.remove(0);
    run(&mut beacons, &mut search)?;
    assert_eq!(search.games().len(), 1);
    Ok(())
}
