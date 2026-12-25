#[path = "support/counting.rs"]
mod counting;
#[path = "support/ring.rs"]
#[allow(dead_code)]
mod ring;

use counting::allocations;
use ring::Ring;
use std::net::SocketAddr;
use std::time::{Duration, Instant};
use std::{env, thread};
use thrust_core::{Error, Result};
use thrust_net::{
    Key, Link, Peers, PeersDesc, PeersState, PeersStats, Sealed, Storm, Trust, UdpLink, Weather,
};

struct Outcome {
    history: Vec<u64>,
    sure: usize,
    ticks: u32,
    stats: PeersStats,
    micros: Vec<f32>,
    allocations: usize,
}

fn number(name: &str, default: f32) -> f32 {
    let value = env::args().skip_while(|word| word != name).nth(1);
    value.and_then(|value| value.parse().ok()).unwrap_or(default)
}

type Seats = [Option<SocketAddr>; 2];

fn play(link: UdpLink, seats: Seats, seed: u64, secret: Key) -> Result<Outcome> {
    let weather = Weather {
        delay: number("--delay", 40.0) / 1000.0,
        jitter: number("--jitter", 10.0) / 1000.0,
        loss: number("--loss", 5.0) / 100.0,
        doubled: 0.0,
    };
    let link = Storm::new(link, weather, seed);
    if env::args().any(|word| word == "--open") {
        run(link, seats, seed)
    } else {
        run(Sealed::new(link, Trust::Circle { secret }), seats, seed)
    }
}

fn run(link: impl Link<Address = SocketAddr>, seats: Seats, seed: u64) -> Result<Outcome> {
    let desc = PeersDesc {
        foreseen: number("--foreseen", 8.0) as u32,
        delay: number("--wait", 2.0) as u32,
        ..PeersDesc::default()
    };
    let mut peers = Peers::new(link, &seats, desc)?;
    let mut ring = Ring::new(2, seed);
    ring.state_bytes = number("--state", 4096.0) as usize;
    let (start, seconds) = (Instant::now(), f64::from(number("--seconds", 20.0)));
    let mut micros = Vec::with_capacity(1 << 16);
    let mut warm = None;
    while start.elapsed().as_secs_f64() < seconds {
        let begun = Instant::now();
        let steps = peers.update(start.elapsed().as_secs_f64(), &mut ring)?;
        if steps > 0 {
            micros.push(begun.elapsed().as_secs_f32() * 1e6);
        }
        if peers.tick() > 300 && warm.is_none() {
            warm = Some(allocations());
        }
        thread::sleep(Duration::from_millis(1));
    }
    let counted = allocations() - warm.unwrap_or_default();
    if peers.state() != PeersState::Playing {
        return Err(Error::new("duel.state", format!("{:?}", peers.state())));
    }
    micros.sort_unstable_by(f32::total_cmp);
    Ok(Outcome {
        history: std::mem::take(&mut ring.history),
        sure: peers.sure_tick() as usize,
        ticks: peers.tick(),
        stats: peers.stats(),
        micros,
        allocations: counted,
    })
}

fn main() -> Result<()> {
    let links = [UdpLink::bind("127.0.0.1:0")?, UdpLink::bind("127.0.0.1:0")?];
    let [first, second] = [links[0].address()?, links[1].address()?];
    let [a, b] = links;
    let secret = Trust::random_secret()?;
    let (a, b) = thread::scope(|scope| {
        let other = scope.spawn(move || play(b, [Some(first), None], 2, secret));
        (play(a, [None, Some(second)], 1, secret), other.join())
    });
    let b = b.map_err(|_| Error::new("duel.thread", "the second player stopped"))?;
    let (a, b) = (a?, b?);
    let sure = a.sure.min(b.sure);
    for one in [&a, &b] {
        let at = |part: usize| one.micros[(one.micros.len() - 1) * part / 100];
        println!(
            "{} ticks, update {:.1} us (99 % {:.1}), {} allocations, {:.1} KB/s, {:?}",
            one.ticks,
            at(50),
            at(99),
            one.allocations,
            one.stats.sent_bytes as f32 / 1000.0 * 60.0 / one.ticks as f32,
            one.stats
        );
    }
    if a.history[1..=sure] != b.history[1..=sure] {
        return Err(Error::new("duel.split", "the games differ"));
    }
    println!("ok, {sure} ticks are the same in both games");
    Ok(())
}
