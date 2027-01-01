#![allow(clippy::unwrap_used)]

#[path = "../examples/repair/task.rs"]
mod task;
#[path = "../examples/repair/yard.rs"]
mod yard;

use serde_json::{Value, json};
use thrust_agent::Session;
use yard::{Yard, setup};

const MOST_BYTES: usize = 2048;

struct Desk {
    yard: Yard,
    session: Session<Yard>,
}

impl Desk {
    fn ask(&mut self, request: Value) -> Value {
        let mut answer = self.session.answer(&mut self.yard, &request);
        assert!(answer.to_string().len() <= MOST_BYTES, "{request} gave {answer}");
        assert!(answer.get("ok").is_some(), "{request} gave {answer}");
        answer["ok"].take()
    }
}

fn repairs(level: usize) -> Value {
    match level {
        1 => json!({"do": "change", "resource": {"Rules": {"walk": 3.0}}}),
        2 => json!({"do": "change", "entity": "16v0", "set": {"Route": {"to": "4v0"}}}),
        3 => json!({"do": "change", "resource": {"Rules": {"reach": 0.3}}}),
        4 => json!({"do": "change", "resource": {"Truck": {"every": 1200}}}),
        5 => json!({"do": "change", "resource": {"Rules": {"low_battery": 0.2}}}),
        _ => json!({"do": "change", "entity": "5v0", "set": {"Charger": {"power": 0.25, "plugs": 1.0}}}),
    }
}

#[test]
fn a_sound_yard_keeps_the_brief() {
    let delivered = task::judge(&mut Yard::new().unwrap()).unwrap();
    println!("{delivered:?}");
}

#[test]
fn each_fault_breaks_the_yard_and_can_be_repaired_through_requests() {
    let folder = std::env::temp_dir().join(format!("thrust-repair-{}", std::process::id()));
    std::thread::scope(|scope| {
        for level in 1..=task::LEVELS {
            let folder = folder.clone();
            scope.spawn(move || {
                let error = task::judge(&mut task::broken(level).unwrap()).unwrap_err();
                println!("{level}: {error}");
                assert_eq!(error.code, "repair.still_broken");
                let mut setup = setup("repair");
                setup.folder = folder;
                let mut desk = Desk {
                    yard: task::broken(level).unwrap(),
                    session: Session::new(setup),
                };
                let info = desk.ask(json!({"do": "info"}));
                assert!(info["step_seconds"].is_number());
                assert_eq!(info["notes"]["Truck.every"], "steps between two visits");
                assert!(
                    info.get("more_notes")
                        .or(info.get("notes_without_a_field"))
                        .is_none()
                );
                let info = desk.ask(json!({"do": "info", "what": "events"}));
                assert!(info.to_string().contains("yard.brief"), "{info}");
                desk.ask(json!({"do": "time", "action": "step", "count": 7200}));
                let carriers = desk.ask(json!({"do": "query", "with": ["Carrier", "Route", "Position"]}));
                assert_eq!(carriers["cut_by"], "bytes");
                let broken = desk.ask(json!({"do": "info", "what": "broken"}));
                let rows = broken["broken"].as_array().unwrap();
                assert_eq!(rows.is_empty(), level != 6, "{broken}");
                desk.ask(repairs(level));
                let name = format!("level-{level}");
                let saved = desk.ask(json!({"do": "state", "action": "save", "name": name, "file": true}));
                task::judge_file(saved["file"].as_str().unwrap().as_ref()).unwrap();
            });
        }
    });
    let _ = std::fs::remove_dir_all(folder);
}
