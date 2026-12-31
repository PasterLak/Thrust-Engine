#![allow(clippy::unwrap_used)]

use thrust_core::Random;
use thrust_counting::bench;
use thrust_rules::{Limits, Rules, Value};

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

#[test]
#[ignore = "benchmark"]
fn bench_rules() {
    let mut rules = Rules::new(TEXT, Limits::default()).unwrap();
    let [side, near, health, friend] =
        ["side", "near", "health", "friend"].map(|name| rules.relation(name, 2).unwrap());
    rules.relation("hidden", 1).unwrap();
    let sides = ["orcs", "humans"].map(|name| rules.name(name));
    let mut random = Random::new(1);
    let mut pick = |most: u64| (random.unit() * most as f32) as u64 % most;
    for fighter in 0..FIGHTERS {
        let own = Value::Thing(fighter);
        let other = Value::Thing((fighter + 2) % FIGHTERS);
        rules.put(side, &[own, sides[(fighter % 2) as usize]]).unwrap();
        rules.put(health, &[own, 50.into()]).unwrap();
        rules.put(friend, &[own, other]).unwrap();
        rules.put(near, &[own, Value::Thing(pick(FIGHTERS))]).unwrap();
    }
    for (name, changes) in [
        ("rules/1 of 1000 fighters moves", 1),
        ("rules/100 of 1000 fighters move", 100),
        ("rules/1000 of 1000 fighters move", FIGHTERS),
    ] {
        bench(name, || {
            for _ in 0..changes {
                let fighter = Value::Thing(pick(FIGHTERS));
                let other = Value::Thing(pick(FIGHTERS));
                rules.set(near, &[fighter, other]).unwrap();
                let left = Value::Number(pick(100) as i64);
                rules.set(health, &[fighter, left]).unwrap();
            }
            rules.solve().unwrap();
        });
    }
}
