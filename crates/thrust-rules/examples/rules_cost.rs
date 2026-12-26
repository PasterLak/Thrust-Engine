use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;
use thrust_core::{Error, Random, Result};
use thrust_rules::{Limits, Rules, Value};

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

const TEXT: &str = "
war(orcs, humans).
war(A, B) :- war(B, A).
strong(X) :- health(X, H), H >= 20.
attacks(X, Y) :- near(X, Y), side(X, A), side(Y, B), war(A, B), strong(X), not hidden(Y).
flees(X) :- near(X, Y), side(X, A), side(Y, B), war(A, B), not strong(X).
helped(X) :- attacks(_, X).
knows(X) :- attacks(X, _).
knows(Y) :- knows(X), friend(X, Y).
";
const FIGHTERS: u64 = 1000;
const FRAMES: usize = 600;

fn main() -> Result<()> {
    let mut rules = Rules::new(TEXT, Limits::default())?;
    let [side, near, health, friend] =
        ["side", "near", "health", "friend"].map(|name| rules.relation(name, 2));
    let (side, near, health, friend) = (side?, near?, health?, friend?);
    rules.relation("hidden", 1)?;
    let sides = ["orcs", "humans"].map(|name| rules.name(name));
    let mut random = Random::new(1);
    let mut pick = |most: u64| (random.unit() * most as f32) as u64 % most;
    for fighter in 0..FIGHTERS {
        let own = Value::Thing(fighter);
        rules.put(side, &[own, sides[(fighter % 2) as usize]])?;
        rules.put(health, &[own, 50.into()])?;
        rules.put(friend, &[own, Value::Thing((fighter + 2) % FIGHTERS)])?;
        rules.put(near, &[own, Value::Thing(pick(FIGHTERS))])?;
    }
    let mut report = |name: &str, changes: u64| -> Result<()> {
        let mut times = Vec::with_capacity(FRAMES);
        let mut before = 0;
        for frame in 0..FRAMES * 2 {
            for _ in 0..changes {
                let fighter = Value::Thing(pick(FIGHTERS));
                rules.set(near, &[fighter, Value::Thing(pick(FIGHTERS))])?;
                rules.set(health, &[fighter, Value::Number(pick(100) as i64)])?;
            }
            if frame == FRAMES {
                before = ALLOCATIONS.load(Ordering::Relaxed);
            }
            let start = Instant::now();
            rules.solve()?;
            if frame >= FRAMES {
                times.push(start.elapsed().as_secs_f32() * 1000.0);
            }
        }
        let made = ALLOCATIONS.load(Ordering::Relaxed) - before;
        times.sort_unstable_by(f32::total_cmp);
        println!(
            "{name}: median {:.4} ms, 99 % {:.4} ms, {made} heap allocations",
            times[FRAMES / 2],
            times[FRAMES * 99 / 100]
        );
        if made > 0 {
            return Err(Error::new("rules.memory", "solving allocates"));
        }
        Ok(())
    };
    report("every fighter moves and is hurt", FIGHTERS)?;
    report("1000 fighters, 5000 facts, nothing new", 0)?;
    report("10 fighters move and are hurt", 10)?;
    println!("memory: {} KiB", rules.bytes() / 1024);
    Ok(())
}
