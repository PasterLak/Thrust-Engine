use std::env;
use std::net::SocketAddr;
use std::thread::sleep;
use std::time::{Duration, Instant};
use thrust_core::{Error, Result};
use thrust_net::{Broker, BrokerDesc, BrokerStats, Link, Rendezvous, RoomDesc, RoomState, UdpLink, Way};

const PAUSE: Duration = Duration::from_millis(1);

fn number(name: &str, default: u32) -> u32 {
    let value = env::args().skip_while(|word| word != name).nth(1);
    value.and_then(|value| value.parse().ok()).unwrap_or(default)
}

fn desc() -> BrokerDesc {
    let usual = BrokerDesc::default();
    BrokerDesc {
        rooms_per_address: usual.rooms_per_address,
        rooms: number("--rooms", usual.rooms as u32) as usize,
        relayed_bytes_a_second: number("--relay", usual.relayed_bytes_a_second),
    }
}

fn serve() -> Result<()> {
    let link = UdpLink::bind(("0.0.0.0", number("--port", 7777) as u16))?;
    println!("broker at {}", link.address()?);
    let mut broker = Broker::new(link, desc());
    let start = Instant::now();
    let mut told = BrokerStats::default();
    loop {
        broker.update(start.elapsed().as_secs_f64())?;
        let stats = broker.stats();
        if (stats.rooms, stats.members) != (told.rooms, told.members) {
            println!("{stats:?}");
            told = stats;
        }
        sleep(PAUSE);
    }
}

fn attempt() -> Result<()> {
    let own = SocketAddr::from(([127, 0, 0, 1], 0));
    let link = UdpLink::bind(own)?;
    let address = link.address()?;
    let mut broker = Broker::new(link, desc());
    let player = || Ok::<_, Error>(Rendezvous::new(UdpLink::bind(own)?, address, 1, None));
    let (mut first, mut second) = (player()?, player()?);
    first.open(&RoomDesc {
        seats: 2,
        listed: true,
        mesh: false,
        info: b"try",
    })?;
    let start = Instant::now();
    let mut bytes = [0; 1300];
    let mut heard = 0;
    while start.elapsed() < Duration::from_secs(5) && heard < 100 {
        let now = start.elapsed().as_secs_f64();
        broker.update(now)?;
        for player in [&mut first, &mut second] {
            player.pass_time(now);
            while player.receive(&mut bytes)?.is_some() {
                heard += 1;
            }
            let friend = player.friends().next();
            if let Some(friend) = friend.filter(|friend| matches!(friend.way, Way::Direct(_))) {
                player.send(friend.address, b"hello")?;
            }
        }
        if let Some(code) = first.code().filter(|_| second.state() == RoomState::Outside) {
            println!("room {code} after {:.0} ms", now * 1000.0);
            second.join(code);
        }
        sleep(PAUSE);
    }
    if heard < 100 {
        return Err(Error::new("broker.try", "the players did not meet"));
    }
    println!(
        "ok, 100 packets sent directly after {:.0} ms",
        start.elapsed().as_secs_f32() * 1000.0
    );
    Ok(())
}

fn main() -> Result<()> {
    if env::args().any(|word| word == "--try") {
        attempt()
    } else {
        serve()
    }
}
