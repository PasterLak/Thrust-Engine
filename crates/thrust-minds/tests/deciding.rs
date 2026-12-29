use std::collections::HashMap;
use thrust_core::{Error, Result};
use thrust_minds::{Ask, Formula, Host, Mind, State, Status, read};

#[derive(Default)]
struct Actor {
    values: HashMap<String, f32>,
    ends: HashMap<String, Status>,
    log: Vec<String>,
}

impl Actor {
    fn set(&mut self, name: &str, value: f32) {
        self.values.insert(name.into(), value);
    }

    fn told(&mut self) -> String {
        std::mem::take(&mut self.log).join(" ")
    }
}

impl Host for Actor {
    fn value(&mut self, ask: &Ask) -> Result<f32> {
        if ask.name == "twice" {
            return Ok(ask.number(0, self)?.unwrap_or_default() * 2.0);
        }
        let known = self.values.get(&ask.text).copied();
        known.ok_or_else(|| Error::new("test.unknown", ask.text.clone()))
    }

    fn act(&mut self, deed: &Ask, fresh: bool) -> Result<Status> {
        self.log
            .push(format!("{}{}", if fresh { "+" } else { "" }, deed.text));
        Ok(self.ends.get(&deed.name).copied().unwrap_or(Status::Busy))
    }

    fn leave(&mut self, deed: &Ask) -> Result<()> {
        self.log.push(format!("-{}", deed.text));
        Ok(())
    }
}

#[allow(clippy::unwrap_used)]
fn turn(mind: &Mind, state: &mut State, actor: &mut Actor) -> String {
    mind.step(state, 0.5, actor).unwrap();
    actor.told()
}

#[test]
fn formulas_count_as_expected() {
    let mut actor = Actor::default();
    actor.set("food", 30.0);
    actor.set("Red.Hero.health", 5.0);
    actor.set("sees(big_red, 3)", 1.0);
    for (text, value) in [
        ("1 + 2 * 3 - 4 / 2", 5.0),
        ("(1 + 2) * -3", -9.0),
        ("100 - food", 70.0),
        ("Red.Hero.health <= 5 and sees(big_red, 3)", 1.0),
        ("food and 2", 1.0),
        ("not food or 0", 0.0),
        ("food > 5 or missing", 1.0),
        ("food < 5 and missing", 0.0),
        ("1 / 0", 0.0),
        ("twice(food + 1)", 62.0),
        ("0.1 + 0.2 == 0.3", 1.0),
        ("not not true", 1.0),
    ] {
        let found = Formula::read(text).unwrap().value(&mut actor).unwrap();
        assert!((found - value).abs() < 1e-5, "{text} gave {found}");
    }
    assert!(Formula::read("missing").unwrap().value(&mut actor).is_err());
}

#[test]
fn the_first_condition_interrupts_and_leaves() {
    let text = "mind guard {
        when health < 20 until health > 80 { flee }
        when sees { chase hit }
        walk(a) // notes may stand here
        wait 1
        walk(b) # and here
    }";
    let minds = read(text).unwrap();
    let (mind, mut state, mut actor) = (&minds[0], State::default(), Actor::default());
    actor.set("health", 100.0);
    actor.set("sees", 0.0);
    assert_eq!(turn(mind, &mut state, &mut actor), "+walk(a)");
    assert_eq!(turn(mind, &mut state, &mut actor), "walk(a)");
    actor.ends.insert("walk".into(), Status::Done);
    assert_eq!(turn(mind, &mut state, &mut actor), "walk(a)");
    actor.ends.clear();
    assert_eq!(turn(mind, &mut state, &mut actor), "+walk(b)");
    actor.set("sees", 1.0);
    assert_eq!(turn(mind, &mut state, &mut actor), "-walk(b) +chase");
    actor.ends.insert("chase".into(), Status::Done);
    assert_eq!(turn(mind, &mut state, &mut actor), "chase +hit");
    assert_eq!(turn(mind, &mut state, &mut actor), "hit");
    actor.set("health", 10.0);
    assert_eq!(turn(mind, &mut state, &mut actor), "-hit +flee");
    actor.set("health", 50.0);
    assert_eq!(turn(mind, &mut state, &mut actor), "flee");
    assert_eq!(mind.doing(&state).unwrap().name, "flee");
    actor.set("health", 90.0);
    actor.set("sees", 0.0);
    assert_eq!(turn(mind, &mut state, &mut actor), "-flee +walk(a)");
}

#[test]
fn a_failure_goes_on_to_the_next_condition() {
    let minds = read("mind a { when 1 { shoot } when 1 { hit } }").unwrap();
    let (mut state, mut actor) = (State::default(), Actor::default());
    actor.ends.insert("shoot".into(), Status::Failed);
    assert_eq!(turn(&minds[0], &mut state, &mut actor), "+shoot +hit");
    assert_eq!(turn(&minds[0], &mut state, &mut actor), "hit");
    actor.ends.insert("hit".into(), Status::Done);
    assert_eq!(turn(&minds[0], &mut state, &mut actor), "hit");
    actor.ends.clear();
    assert_eq!(turn(&minds[0], &mut state, &mut actor), "+shoot");
}

#[test]
fn the_strongest_wish_is_kept_until_it_is_done() {
    let text = "mind home { choose { want 100 - food { eat } want tired { sleep } want 1 { rest } } }";
    let minds = read(text).unwrap();
    let (mut state, mut actor) = (State::default(), Actor::default());
    actor.set("food", 90.0);
    actor.set("tired", 40.0);
    assert_eq!(turn(&minds[0], &mut state, &mut actor), "+sleep");
    actor.set("food", 0.0);
    assert_eq!(turn(&minds[0], &mut state, &mut actor), "sleep");
    actor.ends.insert("sleep".into(), Status::Done);
    assert_eq!(turn(&minds[0], &mut state, &mut actor), "sleep");
    assert_eq!(turn(&minds[0], &mut state, &mut actor), "+eat");
}

#[test]
fn repeats_and_choices_keep_their_place() {
    let text = "mind a { repeat 2 { step wait 1 } if rich { buy } else if poor { beg } else { idle } end }";
    let minds = read(text).unwrap();
    let (mut state, mut actor) = (State::default(), Actor::default());
    actor.set("rich", 0.0);
    actor.set("poor", 1.0);
    actor.ends.insert("step".into(), Status::Done);
    let turns: Vec<_> = (0..6).map(|_| turn(&minds[0], &mut state, &mut actor)).collect();
    assert_eq!(turns, ["+step", "", "+step", "+beg", "beg", "beg"]);
    actor.set("poor", 0.0);
    actor.ends.insert("beg".into(), Status::Done);
    assert_eq!(turn(&minds[0], &mut state, &mut actor), "beg +end");
}

#[test]
fn a_mind_that_only_waits_does_not_hang() {
    let minds = read("mind a { } mind b { repeat 1000 { } } mind c { when 1 { } }").unwrap();
    let mut actor = Actor::default();
    for mind in &minds {
        let mut state = State::default();
        for _ in 0..10 {
            assert_eq!(turn(mind, &mut state, &mut actor), "");
        }
    }
}

#[test]
fn wrong_texts_name_their_line() {
    for (text, line, part) in [
        ("mind a {\n go(\n}", 3, "value is missing"),
        ("mind a {\n when { go }\n}", 2, "value is missing"),
        ("mind a {\n go", 2, "the end"),
        ("mind a { }\nmind a { }", 2, "two minds"),
        ("mind a { choose { go } }", 1, "want is missing"),
        ("go", 1, "mind name"),
        ("mind a {\n say(\"x\n}", 2, "does not end"),
        ("mind a { wait 1x }", 1, "no number"),
        ("mind a { } $", 1, "no meaning"),
    ] {
        let error = read(text).unwrap_err().message.to_string();
        assert!(
            error.starts_with(&format!("line {line}:")) && error.contains(part),
            "{text}: {error}"
        );
    }
    let deep = format!("mind a {} go {}", "{ when 1 ".repeat(40), "}".repeat(40));
    assert!(read(&deep).is_err());
    assert!(Formula::read(&"(".repeat(100_000)).is_err());
    assert!(Formula::read(&"-".repeat(100_000)).is_err());
    assert!(Formula::read(&"a(".repeat(100_000)).is_err());
}

#[test]
fn one_sign_sets_and_compares_and_waits_may_have_brackets() {
    let text = "mind a { when mood = 2 { rest } mood = 1 + 1 wait(0) }";
    let minds = read(text).unwrap();
    let old = read("mind a { when mood == 2 { rest } set(mood, 1 + 1) wait 0 }").unwrap();
    let (mut state, mut actor) = (State::default(), Actor::default());
    actor.set("mood", 0.0);
    actor.ends.insert("set".into(), Status::Done);
    let [one, two] = [&minds[0], &old[0]].map(|mind| {
        let deed = &mind.deeds()[1];
        (
            deed.name.clone(),
            deed.text_of(0).to_owned(),
            deed.text_of(1).to_owned(),
        )
    });
    assert_eq!(one, two);
    assert_eq!(turn(&minds[0], &mut state, &mut actor), "+mood = 1 + 1");
    actor.set("mood", 2.0);
    assert_eq!(turn(&minds[0], &mut state, &mut actor), "+rest");
    for wrong in ["mind a { mood = }", "mind a { = 2 }", "mind a { near(b) = 2 }"] {
        assert!(read(wrong).is_err(), "{wrong}");
    }
}

#[test]
fn the_running_line_is_known() {
    let text = "mind a {\n when sees {\n  hit\n }\n repeat 2 {\n  step\n  wait 1\n }\n if rich {\n  buy\n }\n choose {\n  want 1 {\n   beg\n  }\n }\n}";
    let minds = read(text).unwrap();
    let mind = &minds[0];
    let (mut state, mut actor) = (State::default(), Actor::default());
    actor.set("sees", 0.0);
    actor.set("rich", 1.0);
    assert_eq!(mind.line(&state), None);
    let mut lines = Vec::new();
    actor.ends.insert("step".into(), Status::Done);
    for _ in 0..4 {
        turn(mind, &mut state, &mut actor);
        lines.push(mind.line(&state));
    }
    assert_eq!(lines, [Some(7), None, Some(7), Some(10)]);
    actor.ends.insert("buy".into(), Status::Done);
    turn(mind, &mut state, &mut actor);
    assert_eq!(mind.line(&state), Some(14));
    actor.set("sees", 1.0);
    turn(mind, &mut state, &mut actor);
    assert_eq!(mind.line(&state), Some(3));
}
