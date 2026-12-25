#[path = "support/arena.rs"]
mod arena;

use arena::{Arena, Pilot};
use std::alloc::{GlobalAlloc, Layout, System};
use std::net::SocketAddr;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use thrust_core::{Error, Result};
use thrust_net::{Guest, GuestDesc, Host, HostDesc, Storm, UdpLink, Weather};

struct Counting;

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[allow(unsafe_code)]
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }
}

const WALKERS: usize = 300;
const WARM: f64 = 3.0;

fn number(name: &str, otherwise: f32) -> f32 {
    let mut arguments = std::env::args().skip_while(|argument| argument != name).skip(1);
    arguments
        .next()
        .and_then(|text| text.parse().ok())
        .unwrap_or(otherwise)
}

fn weather() -> Weather {
    Weather {
        delay: number("--delay", 100.0) / 1000.0,
        jitter: number("--jitter", 10.0) / 1000.0,
        loss: number("--loss", 5.0) / 100.0,
        doubled: 0.0,
    }
}

fn wait() {
    std::thread::sleep(Duration::from_millis(1));
}

fn join(address: &str, seconds: f64) -> Result<()> {
    let host: SocketAddr = address.parse().map_err(Error::wrap("online.address", address))?;
    let link = Storm::new(UdpLink::bind("127.0.0.1:0")?, weather(), 2);
    let mut guest = Guest::new(link, host, GuestDesc::default());
    let mut pilot = Pilot::new(8);
    let start = Instant::now();
    let mut costs = Vec::with_capacity(1 << 16);
    let mut before = 0;
    loop {
        let now = start.elapsed().as_secs_f64();
        if now > seconds {
            break;
        }
        if pilot.quiet && now > WARM {
            pilot.quiet = false;
            before = ALLOCATIONS.load(Ordering::Relaxed);
        }
        let steps = guest.update(now, &mut pilot)?;
        if steps > 0 && costs.len() < costs.capacity() {
            costs.push((start.elapsed().as_secs_f64() - now) as f32 * 1e6);
        }
        wait();
    }
    let allocations = ALLOCATIONS.load(Ordering::Relaxed) - before;
    costs.sort_unstable_by(f32::total_cmp);
    let stats = guest.stats();
    println!(
        "client: {} of {} compared places were wrong, {:.3} m at most, tick {}, round trip {:.0} ms, loss {:.1} %",
        pilot.wrong,
        pilot.compared,
        pilot.worst,
        guest.tick(),
        stats.trip * 1000.0,
        stats.loss * 100.0
    );
    println!(
        "client: {:.1} us a tick in the middle, {:.1} us 99 %, {allocations} allocations after the start, {:.1} KB/s up",
        costs.get(costs.len() / 2).copied().unwrap_or(0.0),
        costs.get(costs.len() * 99 / 100).copied().unwrap_or(0.0),
        stats.sent_bytes as f64 / 1024.0 / seconds
    );
    guest.leave()?;
    if pilot.compared < 50 || pilot.wrong * 50 > pilot.compared || stats.clock_resets > 1 {
        return Err(Error::new("online.step", "the programs are out of step"));
    }
    Ok(())
}

fn serve(seconds: f64) -> Result<()> {
    let socket = UdpLink::bind("127.0.0.1:0")?;
    let address = socket.address()?.to_string();
    let mut host = Host::new(Storm::new(socket, weather(), 1), HostDesc::default())?;
    let mut arena = Arena::new(WALKERS);
    let own = std::env::current_exe().map_err(Error::wrap("online.start", "own program"))?;
    let passed = std::env::args().skip(1);
    let mut other = Command::new(own)
        .args(["--join", &address])
        .args(passed)
        .spawn()
        .map_err(Error::wrap("online.start", "second program"))?;
    let start = Instant::now();
    let mut stats = None;
    let mut costs = Vec::with_capacity(1 << 16);
    let result = loop {
        let now = start.elapsed().as_secs_f64();
        if host.update(now, &mut arena)? > 0 && costs.len() < costs.capacity() {
            costs.push((start.elapsed().as_secs_f64() - now) as f32 * 1e6);
        }
        stats = host.stats(0).or(stats);
        if let Some(status) = other
            .try_wait()
            .map_err(Error::wrap("online.start", "second program"))?
        {
            break status;
        }
        wait();
    };
    costs.sort_unstable_by(f32::total_cmp);
    let stats = stats.unwrap_or_default();
    println!(
        "server: tick {}, {} commands missed, {:.1} KB/s down for {} things, {:.1} us a tick in the middle, {:.1} us 99 %",
        host.tick(),
        stats.missed,
        stats.sent_bytes as f64 / 1024.0 / seconds,
        WALKERS + 1,
        costs.get(costs.len() / 2).copied().unwrap_or(0.0),
        costs.get(costs.len() * 99 / 100).copied().unwrap_or(0.0)
    );
    let good = result.success();
    good.then_some(())
        .ok_or_else(|| Error::new("online.step", "the second program failed"))
}

fn main() -> Result<()> {
    let seconds = f64::from(number("--seconds", 20.0));
    let mut arguments = std::env::args()
        .skip_while(|argument| argument != "--join")
        .skip(1);
    match arguments.next() {
        Some(address) => join(&address, seconds),
        None => serve(seconds),
    }
}
