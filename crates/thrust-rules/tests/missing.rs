use std::time::Instant;
use thrust_rules::{Limits, Rules, Value};

const DOORS: &str = "
key(red, door).
key(blue, gate).
opens(X) :- key(Key, X), takes(Key).
opens(X) :- broken(X).
takes(Key) :- lies(Key, Room), reached(Room), not guarded(Key).
reached(hall).
reached(Room) :- behind(Room, X), opens(X).
guarded(Key) :- dragon(D), near(D, Key), health(D, H), H > 0.
behind(yard, door).
behind(vault, gate).
wrong(X) :- key(_, X), not opens(X).
";

fn asked(rules: &mut Rules, name: &str, words: &[&str]) -> String {
    let relation = rules.relation(name, words.len());
    let relation = relation.unwrap_or_else(|error| panic!("{error}"));
    let row: Vec<_> = words
        .iter()
        .map(|word| (*word != "_").then(|| rules.name(word)))
        .collect();
    let reason = rules.explain_missing(relation, &row);
    reason.map_or_else(String::new, |reason| reason.to_string())
}

fn doors(facts: &str) -> Rules {
    let made = Rules::new(&format!("{DOORS}{facts}"), Limits::default());
    let mut rules = made.unwrap_or_else(|error| panic!("{error}"));
    rules.solve().unwrap_or_else(|error| panic!("{error}"));
    rules
}

#[test]
fn what_is_missing_is_followed_through_the_rules() {
    let mut rules =
        doors("lies(red, hall). lies(blue, yard). dragon(smaug). near(smaug, red). health(smaug, 9).");
    let text = asked(&mut rules, "opens", &["gate"]);
    let lines: Vec<_> = text.lines().map(str::trim).collect();
    assert_eq!(
        lines[..6],
        [
            "not opens(gate)",
            "not takes(blue), line 4",
            "not reached(yard), line 6",
            "not opens(door), line 8",
            "not takes(red), line 4",
            "guarded(red), line 6",
        ],
        "{text}"
    );
    assert!(lines.contains(&"health(smaug, 9)") && lines.contains(&"not broken(gate), line 5"));
    assert!(asked(&mut rules, "reached", &["hall"]).is_empty());
    assert!(asked(&mut rules, "opens", &["_"]).starts_with("not opens(_)"));
    assert_eq!(asked(&mut rules, "broken", &["gate"]), "not broken(gate)");
}

#[test]
fn a_result_tells_its_not_conditions_too() {
    let mut rules = doors("lies(red, hall). lies(blue, vault).");
    let (wrong, gate) = (rules.relation("wrong", 1).unwrap(), rules.name("gate"));
    let whole = rules.explain_whole(wrong, &[gate]).unwrap();
    let facts: Vec<_> = whole.because.iter().map(|part| part.fact.as_str()).collect();
    assert_eq!(facts, ["key(blue, gate)", "not opens(gate)"]);
    let text = whole.to_string();
    assert_eq!(text.matches("not opens(gate)").count(), 2, "{text}");
    let plain = rules.explain(wrong, &[gate]).unwrap();
    assert_eq!(plain.because.len(), 1);
}

#[test]
fn a_comparison_that_fails_is_shown() {
    let mut rules = Rules::new("old(X) :- age(X, A), A >= 60. age(tom, 20).", Limits::default()).unwrap();
    rules.solve().unwrap();
    assert!(asked(&mut rules, "old", &["tom"]).contains("not 20 >= 60, line 1"));
}

#[test]
fn large_worlds_and_circles_end_soon() {
    let text = "
        way(A, B) :- road(A, B).
        way(A, C) :- way(A, B), way(B, C).
        way(A, C) :- way(A, B), road(B, C), way(B, C).
        lost(A) :- road(A, B), road(B, C), road(C, D), road(D, E), E < 0.
    ";
    let mut rules = Rules::new(text, Limits::default()).unwrap();
    let road = rules.relation("road", 2).unwrap();
    let way = rules.relation("way", 2).unwrap();
    let lost = rules.relation("lost", 1).unwrap();
    for from in 0..12 {
        for to in 0..12 {
            rules
                .put(road, &[Value::Number(from), Value::Number(to)])
                .unwrap();
        }
    }
    rules.solve().unwrap();
    let start = Instant::now();
    let far = [Some(Value::Number(1)), Some(Value::Number(99))];
    assert!(rules.explain_missing(way, &far).is_some());
    assert!(rules.explain_missing(lost, &[None]).is_some());
    assert!(start.elapsed().as_secs() < 2);
}
