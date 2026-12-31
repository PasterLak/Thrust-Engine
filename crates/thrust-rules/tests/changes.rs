use std::collections::BTreeSet;
use thrust_core::Random;
use thrust_rules::{Limits, Relation, Rules, Value};

const PEOPLE: usize = 24;
const ROUNDS: usize = 70;
const TEXT: &str = "
even(0).
friend(A, B) :- likes(A, B), likes(B, A).
group(A, B) :- friend(A, B), A != B.
group(A, C) :- group(A, B), friend(B, C).
left(A) :- person(A), not group(A, _).
odd(A) :- person(A), next(B, A), even(B).
even(A) :- person(A), next(B, A), odd(B).
rich(A) :- gold(A, N), N > 6.
rich(A) :- group(A, B), gold(B, N), N > 8.
envies(A, B) :- likes(A, B), rich(B), not rich(A), not group(A, B).
self(A) :- group(A, B), group(B, A), likes(A, A).
feud(A, B) :- envies(A, C), envies(B, C), A < B.
quiet :- person(_), not anger(_).
anger(A) :- feud(A, _), left(A).
";
const RESULTS: [(&str, usize); 11] = [
    ("friend", 2),
    ("group", 2),
    ("left", 1),
    ("odd", 1),
    ("even", 1),
    ("rich", 1),
    ("envies", 2),
    ("self", 1),
    ("feud", 2),
    ("quiet", 0),
    ("anger", 1),
];
const GIVEN: [(&str, usize); 4] = [("person", 1), ("likes", 2), ("next", 2), ("gold", 2)];

type Rows = BTreeSet<Vec<i64>>;

fn plain(row: &[Value]) -> Vec<i64> {
    row.iter()
        .map(|value| match value {
            Value::Number(number) => *number,
            other => panic!("{other:?}"),
        })
        .collect()
}

fn all(rules: &Rules, relation: Relation) -> Rows {
    let rows: Rows = rules.rows(relation).map(plain).collect();
    assert_eq!(rows.len(), rules.rows(relation).count());
    rows
}

#[test]
fn following_changes_gives_what_a_fresh_start_gives() {
    for (seed, changes) in [(1, 1), (2, 3), (3, 12), (4, 80)] {
        let mut random = Random::new(seed);
        let mut pick = |most: usize| (random.unit() * most as f32) as usize % most;
        let mut rules = Rules::new(TEXT, Limits::default()).unwrap();
        let given = GIVEN.map(|(name, width)| rules.relation(name, width).unwrap());
        let results = RESULTS.map(|(name, width)| rules.relation(name, width).unwrap());
        for own in 0..PEOPLE as i64 {
            rules.put(given[0], &[own.into()]).unwrap();
            rules.put(given[2], &[own.into(), (own + 1).into()]).unwrap();
        }
        let mut before = RESULTS.map(|_| Rows::new());
        for round in 0..ROUNDS {
            for _ in 0..pick(changes) + 1 {
                let kind = pick(12);
                let row = [Value::from(pick(PEOPLE) as i64), Value::from(pick(PEOPLE) as i64)];
                match kind {
                    0 => rules.put(given[0], &row[..1]).unwrap(),
                    1 => drop(rules.remove(given[0], &row[..1]).unwrap()),
                    2 => rules.put(given[2], &row).unwrap(),
                    3 => drop(rules.remove(given[2], &row).unwrap()),
                    4 | 5 => rules.set(given[3], &[row[0], (pick(11) as i64).into()]).unwrap(),
                    6 => drop(rules.remove(given[1], &row).unwrap()),
                    _ if rules.rows(given[1]).count() > 90 => {
                        let taken = rules.rows(given[1]).nth(pick(90)).unwrap().to_vec();
                        rules.remove(given[1], &taken).unwrap();
                    }
                    _ => {
                        rules.put(given[1], &row).unwrap();
                        rules.put(given[1], &[row[1], row[0]]).unwrap();
                    }
                }
            }
            if round % 31 == 30 {
                rules.clear(given[3]).unwrap();
            }
            rules.solve().unwrap();
            let mut fresh = Rules::new(TEXT, Limits::default()).unwrap();
            for ((name, width), relation) in GIVEN.iter().zip(given) {
                let other = fresh.relation(name, *width).unwrap();
                for row in rules.rows(relation) {
                    fresh.put(other, row).unwrap();
                }
            }
            fresh.solve().unwrap();
            for (at, (name, width)) in RESULTS.iter().enumerate() {
                let now = all(&rules, results[at]);
                let wanted = fresh.relation(name, *width).unwrap();
                assert_eq!(now, all(&fresh, wanted), "{name}, seed {seed}, round {round}");
                let appeared: Rows = rules.appeared(results[at]).map(plain).collect();
                assert_eq!(appeared, now.difference(&before[at]).cloned().collect(), "{name}");
                assert_eq!(rules.changed(results[at]), now != before[at], "{name}");
                for row in rules.rows(results[at]) {
                    let reason = rules.explain(results[at], row).unwrap();
                    assert!(reason.line.is_some(), "{name}, seed {seed}, round {round}");
                }
                before[at] = now;
            }
        }
    }
}
