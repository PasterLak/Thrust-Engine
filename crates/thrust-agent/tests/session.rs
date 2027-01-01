#![allow(clippy::unwrap_used)]

mod common;

use common::Bench;
use serde_json::json;

#[test]
fn queries_find_filter_and_sort() {
    let mut bench = Bench::new("query");
    let answer = bench.ok(
        json!({"do": "query", "with": ["Health"], "where": "Health.points > 100", "show": ["Health.points"], "limit": 2}),
    );
    assert_eq!((&answer["total"], &answer["more"]), (&json!(4), &json!(2)));
    assert_eq!(answer["rows"][0], json!({"id": "4v0", "Health.points": 150}));
    let answer = bench.ok(
        json!({"do": "query", "near": {"to": "Player", "radius": 4.5}, "without": ["Player"], "show": ["Health.armor"]}),
    );
    assert_eq!(answer["total"], 3);
    assert_eq!(
        answer["rows"][0],
        json!({"id": "2v0", "distance": 3.162, "Health.armor": 0.1})
    );
    assert_eq!(
        bench.ok(json!({"do": "query", "entity": "Player"})),
        json!({"id": "0v0", "Player": {}, "Position": [0.0, 0.0, 0.0]})
    );
    assert_eq!(
        bench.ok(json!({"do": "query", "resource": "Score.points"})),
        json!({"Score.points": 0})
    );
    for (request, code) in [
        (json!({"with": ["Heath"]}), "reflect.unknown_type"),
        (json!({"where": "Health.point > 3"}), "agent.unknown_path"),
        (json!({"entity": "Health"}), "agent.many_entities"),
        (json!({"entity": "99v0"}), "agent.dead_entity"),
        (json!({"limit": -1}), "agent.arguments"),
        (json!({"wher": "Health.points > 3"}), "agent.arguments"),
    ] {
        let mut request = request;
        request["do"] = "query".into();
        assert_eq!(bench.code(request), code);
    }
}

#[test]
fn default_answers_stay_short() {
    let mut bench = Bench::new("short");
    for index in 0..3000 {
        let position = [index as f32 * 0.01, 0.0, 0.123_456];
        bench.ok(json!({"do": "change", "spawn": {"Position": position, "Health": {"points": index + 9, "armor": 0.3}}}));
    }
    bench.ok(json!({"do": "state", "action": "save", "name": "a"}));
    bench.ok(json!({"do": "time", "action": "step", "count": 20}));
    for request in [
        json!({"do": "info"}),
        json!({"do": "info", "what": "stats"}),
        json!({"do": "info", "what": "memory"}),
        json!({"do": "info", "what": "events"}),
        json!({"do": "query"}),
        json!({"do": "query", "with": ["Position", "Health"], "limit": 1000}),
        json!({"do": "see", "limit": 1000}),
        json!({"do": "state", "action": "diff", "name": "a", "limit": 1000}),
        json!({"do": "time"}),
    ] {
        let answer = bench.ok(request.clone()).to_string();
        assert!(answer.len() < 2048, "{request} gave {} bytes", answer.len());
    }
    let long = json!({"do": "query", "with": ["Position"], "limit": 1000, "bytes": 1_000_000});
    assert_eq!(bench.ok(long)["rows"].as_array().unwrap().len(), 1000);
}

#[test]
fn a_planted_increase_is_told_with_its_owner() {
    let mut bench = Bench::new("memory");
    let ask = json!({"do": "info", "what": "memory"});
    bench.ok(ask.clone());
    bench.game.leak = vec![0; 5000];
    let answer = bench.ok(ask.clone());
    let first = &answer["owners"][0];
    assert_eq!(
        (&first["owner"], &first["grown"], &first["over"]),
        (&json!("leak"), &json!(5000), &json!(true))
    );
    assert!(answer["ram"].as_u64().unwrap() > 5000);
    let again = bench.ok(ask);
    let rows = again["owners"].as_array().unwrap();
    assert!(rows.iter().all(|row| row["grown"] == 0), "{again}");
}

#[test]
fn changes_apply_fully_or_not_at_all() {
    let mut bench = Bench::new("change");
    let spawned = bench
        .ok(json!({"do": "change", "spawn": {"Position": [1, 2, 3], "Health": {"points": 5, "armor": 1}}}));
    let id = spawned["id"].clone();
    let before = bench.ok(json!({"do": "query", "entity": id}));
    let bad = json!({"do": "change", "entity": id, "set": {"Door": {}, "Health": {"points": 7}, "Position": [1, 2]}});
    assert_eq!(bench.code(bad), "reflect.mismatch");
    assert_eq!(bench.ok(json!({"do": "query", "entity": id})), before);
    assert_eq!(
        bench.code(json!({"do": "change", "spawn": {"Health": {"points": 5}}})),
        "reflect.missing_field"
    );
    assert_eq!(bench.ok(json!({"do": "query"}))["total"], 9);

    bench.ok(json!({"do": "change", "entity": id, "set": {"Health": {"points": 7}}, "remove": ["Position"], "parent": "Player"}));
    let after = bench.ok(json!({"do": "query", "entity": id}));
    assert_eq!(after["Health"], json!({"points": 7, "armor": 1.0}));
    assert_eq!((after.get("Position"), &after["parent"]), (None, &json!("0v0")));
    let gone = bench.ok(json!({"do": "change", "entity": "Player", "despawn": true}));
    assert_eq!(gone["despawned"], 2);
    bench.ok(json!({"do": "change", "resource": {"Score": {"points": 8}}}));
    assert_eq!(
        bench.ok(json!({"do": "query", "resource": "Score"}))["Score"]["points"],
        8
    );
    assert_eq!(
        bench.code(json!({"do": "change", "entity": "Door"})),
        "agent.arguments"
    );
}

#[test]
fn time_stops_at_conditions_limits_and_failures() {
    let mut bench = Bench::new("time");
    let step = |more: serde_json::Value| {
        let mut request = json!({"do": "time", "action": "step"});
        for (name, value) in more.as_object().unwrap() {
            request[name] = value.clone();
        }
        request
    };
    let answer = bench.ok(step(
        json!({"input": {"x": 0.25}, "until": "distance(Player, Door) < 1.2"}),
    ));
    assert_eq!(answer, json!({"step": 36, "ran": 36, "stopped": "until"}));
    let answer = bench.ok(step(json!({"until": ["count(Health) = 4", "Score.points > 1"]})));
    assert_eq!(
        (&answer["step"], &answer["events_since"]),
        (&json!(100), &json!(0))
    );
    let events = bench.ok(json!({"do": "info", "what": "events"}));
    assert_eq!(
        events["events"][0],
        json!({"step": 49, "code": "game.death", "text": "2v0"})
    );
    let cursor = events["cursor"].clone();
    let newer = bench.ok(json!({"do": "info", "what": "events", "since": cursor}));
    assert_eq!(newer["events"], json!([]));

    assert_eq!(bench.ok(step(json!({})))["ran"], 1);
    assert_eq!(
        bench.ok(step(json!({"count": 5, "until": "count(Health) = 0"})))["stopped"],
        "count"
    );
    assert_eq!(
        bench.ok(step(json!({"count": 1_000_000, "seconds": 0.01})))["stopped"],
        "time"
    );
    let answer = bench.ok(step(json!({"count": 9, "input": {"fail": true}})));
    assert_eq!(
        (&answer["ran"], &answer["error"]["code"]),
        (&json!(1), &json!("game.failed"))
    );
    assert_eq!(bench.ok(json!({"do": "time"}))["failure"]["code"], "game.failed");
    assert_eq!(
        bench.code(step(json!({"until": "Ghost.x > 1"}))),
        "reflect.unknown_type"
    );
    assert_eq!(
        bench.code(step(json!({"input": {"speed": 1}}))),
        "reflect.unknown_field"
    );
}

#[test]
fn states_restore_and_differences_are_listed() {
    let mut bench = Bench::new("state");
    let hash = json!({"do": "state", "action": "hash"});
    let start = bench.ok(hash.clone());
    let saved = bench.ok(json!({"do": "state", "action": "save", "name": "start", "file": true}));
    assert_eq!(saved["not_saved"].as_array().unwrap().len(), 2);
    let run = json!({"do": "time", "action": "step", "count": 70, "input": {"x": 0.1}});
    bench.ok(run.clone());
    let later = bench.ok(hash.clone());
    let diff = bench.ok(json!({"do": "state", "action": "diff", "name": "start"}));
    assert_eq!((&diff["added"], &diff["removed"]), (&json!(0), &json!(1)));
    assert!(diff.to_string().contains("\"Health.points\":[100,30]"));

    for memory in [true, false] {
        if !memory {
            bench.ok(json!({"do": "state", "action": "drop", "name": "start"}));
        }
        bench.ok(json!({"do": "state", "action": "load", "name": "start"}));
        assert_eq!(bench.ok(hash.clone()), start);
        bench.ok(run.clone());
        assert_eq!(bench.ok(hash.clone()), later);
    }
    assert_eq!(
        bench.code(json!({"do": "state", "action": "load", "name": "never"})),
        "agent.unknown_state"
    );
    assert_eq!(
        bench.code(json!({"do": "state", "action": "save", "name": "../up"})),
        "agent.arguments"
    );
    for index in 0..8 {
        bench.ok(json!({"do": "state", "action": "save", "name": format!("s{index}")}));
    }
    assert_eq!(
        bench.code(json!({"do": "state", "action": "save", "name": "s8"})),
        "agent.too_many_states"
    );
}

#[test]
fn recordings_replay_in_a_new_process_state() {
    let mut bench = Bench::new("record");
    bench.ok(json!({"do": "time", "action": "step", "count": 30, "input": {"x": 0.5}}));
    bench.ok(json!({"do": "state", "action": "record", "name": "run"}));
    assert_eq!(
        bench.code(json!({"do": "state", "action": "record", "name": "two"})),
        "agent.recording"
    );
    bench.ok(json!({"do": "time", "action": "step", "count": 100, "input": {"x": 0.1}}));
    bench.ok(json!({"do": "change", "spawn": {"Position": [1, 1, 1], "Health": {"points": 40, "armor": 2}}}));
    bench.code(json!({"do": "change", "entity": "Player", "parent": "Door", "set": {"Health": {}}}));
    bench.ok(json!({"do": "time", "action": "step", "count": 90, "input": {"x": -0.2}}));
    let stopped = bench.ok(json!({"do": "state", "action": "stop"}));
    assert_eq!(stopped["steps"], 190);

    let replay = json!({"do": "state", "action": "replay", "name": "run"});
    bench.game = common::Game::new();
    let answer = bench.ok(replay.clone());
    assert_eq!((&answer["same"], &answer["steps"]), (&json!(true), &json!(190)));
    assert_eq!(answer["hash"], stopped["hash"]);

    let part = bench.ok(json!({"do": "state", "action": "replay", "name": "run", "count": 10}));
    assert_eq!((&part["same"], &part["step"]), (&json!(true), &json!(40)));

    bench.game.hidden = 0.001;
    let answer = bench.ok(replay);
    assert_eq!(answer["same"], false);
    assert_eq!(answer["diverged_between"], json!([30, 94]));
}

#[test]
fn views_and_pictures_describe_the_scene() {
    let mut bench = Bench::new("see");
    let view = bench.ok(json!({"do": "see", "with": ["Player"]}));
    assert_eq!(view["visible"], 1);
    assert_eq!(
        (&view["rows"][0]["id"], &view["rows"][0]["distance"]),
        (&json!("0v0"), &json!(5.0))
    );
    let picture = bench.ok(json!({"do": "see", "what": "picture", "name": "first"}));
    let file = picture["file"].clone();
    let again = json!({"do": "see", "what": "picture", "name": "second", "compare": file});
    assert_eq!(bench.ok(again.clone())["same"], true);
    bench.ok(json!({"do": "time", "action": "step", "input": {"x": 100}}));
    let changed = bench.ok(again);
    assert_eq!(changed["same"], false);
    assert_eq!(changed["changed_area"], json!([0.0, 0.0, 1.0, 1.0]));
}

#[test]
fn the_catalogue_names_everything() {
    let mut bench = Bench::new("info");
    let answer = bench.ok(json!({"do": "info"}));
    assert_eq!(answer["notes"], json!({"Health.armor": "0 to 1"}));
    assert_eq!(answer["notes_without_a_field"], json!(["Health.armour"]));
    assert_eq!(answer["input"], "{x: f32, fail: bool}");
    assert_eq!(
        answer["components"][1],
        "Health {points: i32, armor: f32}, 8 B, 6 entities"
    );
    assert_eq!(answer["systems"], json!(["drive", "shake", "decay"]));
    let mut hidden: Vec<_> = answer["not_registered"].as_array().unwrap().clone();
    hidden.sort_by_key(|name| name.to_string());
    assert_eq!(hidden, ["Device", "EventLog"]);
    let stats = bench.ok(json!({"do": "info", "what": "stats"}));
    assert_eq!(
        (&stats["entities"], &stats["measures"]["answer"]),
        (&json!(8), &json!(42.0))
    );
    let answer = bench
        .session
        .answer(&mut bench.game, &json!({"id": 5, "do": "dance"}));
    assert_eq!(
        (&answer["id"], &answer["error"]["code"]),
        (&json!(5), &json!("agent.arguments"))
    );
}
