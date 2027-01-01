use thrust_core::Random;
use thrust_rules::{Limits, Rules, Value};

const VILLAGE: &str = "
% who fights whom
war(orcs, humans).
war(A, B) :- war(B, A).
enemy(X, Y) :- side(X, A), side(Y, B), war(A, B).
hidden(X) :- in_bush(X), not lit(X).
attacks(X, Y) :- enemy(X, Y), near(X, Y), health(X, H), H >= 20, not hidden(Y).
flees(X) :- enemy(X, Y), near(X, Y), health(X, H), H < 20.
alarm :- attacks(_, Y), side(Y, humans).
";

fn rules(text: &str) -> Rules {
    Rules::new(text, Limits::default()).unwrap_or_else(|error| panic!("{error}"))
}

fn failure(text: &str) -> String {
    Rules::new(text, Limits::default())
        .err()
        .map_or_else(String::new, |error| error.to_string())
}

#[test]
fn a_village_reacts_to_what_changes() {
    let mut rules = rules(VILLAGE);
    let side = rules.relation("side", 2).unwrap();
    let near = rules.relation("near", 2).unwrap();
    let health = rules.relation("health", 2).unwrap();
    let bush = rules.relation("in_bush", 1).unwrap();
    let lit = rules.relation("lit", 1).unwrap();
    let attacks = rules.relation("attacks", 2).unwrap();
    let flees = rules.relation("flees", 1).unwrap();
    let alarm = rules.relation("alarm", 0).unwrap();
    assert_eq!(rules.undefined().count(), 0);
    let (orcs, humans) = (rules.name("orcs"), rules.name("humans"));
    let (orc, guard) = (Value::Thing(1), Value::Thing(2));
    rules.put(side, &[orc, orcs]).unwrap();
    rules.put(side, &[guard, humans]).unwrap();
    rules.put(near, &[orc, guard]).unwrap();
    rules.set(health, &[orc, 50.into()]).unwrap();
    rules.solve().unwrap();
    assert!(rules.has(attacks, &[orc, guard]) && rules.has(alarm, &[]));
    assert_eq!(rules.appeared(attacks).count(), 1);
    let text = rules.explain(attacks, &[orc, guard]).unwrap().to_string();
    assert!(text.starts_with("attacks(#1, #2), line 7"), "{text}");
    assert!(
        text.contains("war(orcs, humans)") && text.contains("health(#1, 50)"),
        "{text}"
    );
    rules.solve().unwrap();
    assert!(!rules.changed(attacks) && rules.appeared(attacks).count() == 0);
    rules.put(bush, &[guard]).unwrap();
    rules.solve().unwrap();
    assert!(!rules.has(attacks, &[orc, guard]) && !rules.has(alarm, &[]));
    assert!(rules.changed(attacks));
    rules.put(lit, &[guard]).unwrap();
    rules.set(health, &[orc, 10.into()]).unwrap();
    rules.solve().unwrap();
    assert!(!rules.has(attacks, &[orc, guard]) && rules.has(flees, &[orc]));
    assert_eq!(rules.find(health, &[Some(orc), None]).count(), 1);
}

#[test]
fn ways_agree_with_a_plain_search_while_edges_come_and_go() {
    const PLACES: usize = 14;
    let mut rules = rules(
        "way(A, B) :- road(A, B).
         way(A, C) :- way(A, B), road(B, C).
         apart(A, B) :- place(A), place(B), not way(A, B).
         round(A) :- way(A, A).",
    );
    let road = rules.relation("road", 2).unwrap();
    let place = rules.relation("place", 1).unwrap();
    let [way, apart] = ["way", "apart"].map(|name| rules.relation(name, 2).unwrap());
    let round = rules.relation("round", 1).unwrap();
    let mut roads = [[false; PLACES]; PLACES];
    let mut random = Random::new(3);
    let number = |place: usize| Value::Number(place as i64);
    for own in 0..PLACES {
        rules.put(place, &[number(own)]).unwrap();
    }
    for _ in 0..400 {
        for _ in 0..3 {
            let mut pick = || (random.unit() * PLACES as f32) as usize % PLACES;
            let (from, to) = (pick(), pick());
            let row = [number(from), number(to)];
            let dense = roads.iter().flatten().filter(|road| **road).count() > 18;
            roads[from][to] = !roads[from][to] && !dense;
            if roads[from][to] {
                rules.put(road, &row).unwrap();
            } else {
                rules.remove(road, &row).unwrap();
            }
        }
        rules.solve().unwrap();
        for from in 0..PLACES {
            let mut seen = [false; PLACES];
            let mut open = vec![from];
            while let Some(now) = open.pop() {
                for to in 0..PLACES {
                    if roads[now][to] && !std::mem::replace(&mut seen[to], true) {
                        open.push(to);
                    }
                }
            }
            for (to, seen) in seen.into_iter().enumerate() {
                let row = [number(from), number(to)];
                assert_eq!(rules.has(way, &row), seen);
                assert_eq!(rules.has(apart, &row), !seen);
                assert_eq!(rules.explain(way, &row).is_some(), seen);
            }
            assert_eq!(rules.has(round, &[number(from)]), seen[from]);
        }
    }
}

#[test]
fn new_text_keeps_facts_and_handles_and_a_wrong_one_changes_nothing() {
    let mut rules = rules("done(Q) :- kills(Q, N), needs(Q, M), N >= M. needs(rats, 5).");
    let kills = rules.relation("kills", 2).unwrap();
    let done = rules.relation("done", 1).unwrap();
    let rats = rules.name("rats");
    rules.set(kills, &[rats, 5.into()]).unwrap();
    rules.solve().unwrap();
    assert!(rules.has(done, &[rats]));
    assert!(rules.reload("done(Q) :- kills(Q, N, M).").is_err());
    assert!(rules.has(done, &[rats]));
    let harder = "harder. done(Q) :- kills(Q, N), needs(Q, M), N >= M. needs(rats, 4). needs(wolves, 3).";
    rules.reload(harder).unwrap();
    rules.solve().unwrap();
    assert!(rules.has(done, &[rats]) && !rules.changed(done));
    let needs = rules.relation("needs", 2).unwrap();
    assert_eq!(rules.rows(needs).count(), 2);
    rules.reload("done(Q) :- kills(Q, N), N > 9.").unwrap();
    rules.solve().unwrap();
    assert!(!rules.has(done, &[rats]) && rules.changed(done));
}

#[test]
fn wrong_rules_name_their_line() {
    for (text, part) in [
        ("a(X) :- b(X)", "line 1: . is missing"),
        ("\n\na(X) :- b(Y).", "line 3: X of the result"),
        ("a(X) :- b(X), not a(X).", "depends on its own result"),
        ("a(X) :- b(X), Y < 3.", "stands in no other condition"),
        ("a(X) :- b(X).\na(X) :- b(X, 1).", "line 2: "),
        ("a('open).", "does not end"),
        ("a(X).", "a fact holds a variable"),
        ("a(1) :- b(&).", "& has no meaning"),
        ("a(1, 2, 3, 4, 5, 6, 7, 8, 9).", "more than 8 columns"),
    ] {
        let failure = failure(text);
        assert!(failure.contains(part), "{text}: {failure}");
    }
}

#[test]
fn limits_stop_rules_that_grow_too_far() {
    let text = "n(X) :- m(X). p(A, B, C) :- n(A), n(B), n(C).";
    for (limits, facts) in [
        (
            Limits {
                facts: 100,
                work: 1 << 20,
            },
            30,
        ),
        (
            Limits {
                facts: 1 << 20,
                work: 500,
            },
            30,
        ),
        (
            Limits {
                facts: 20,
                work: 1 << 20,
            },
            21,
        ),
    ] {
        let mut rules = Rules::new(text, limits).unwrap();
        let m = rules.relation("m", 1).unwrap();
        let put = (0..facts).try_for_each(|number| rules.put(m, &[number.into()]));
        assert!(put.and_then(|()| rules.solve()).is_err());
        rules.clear(m).unwrap();
        rules.solve().unwrap();
        let n = rules.relation("n", 1).unwrap();
        assert_eq!(rules.rows(n).count(), 0);
        assert!(rules.put(n, &[1.into()]).is_err());
    }
}

#[test]
fn damaged_rules_do_no_harm() {
    thrust_counting::harm_text(VILLAGE, 5000, 1 << 26, |text| {
        let _ = Rules::new(text, Limits::default()).and_then(|mut rules| rules.solve());
    });
}
