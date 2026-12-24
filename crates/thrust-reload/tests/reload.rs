#![allow(clippy::unwrap_used)]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::{env, fs};

const FILES: [&str; 5] = [
    "Cargo.toml",
    "game/Cargo.toml",
    "game/src/lib.rs",
    "host/Cargo.toml",
    "host/src/main.rs",
];

struct Sample {
    folder: PathBuf,
    source: String,
}

struct Host {
    process: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Sample {
    fn new() -> Self {
        let own = Path::new(env!("CARGO_MANIFEST_DIR"));
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("reload-sample");
        let engine = own.parent().unwrap().to_str().unwrap().replace('\\', "/");
        for name in FILES {
            let text = fs::read_to_string(own.join("tests/sample").join(name)).unwrap();
            let target = folder.join(name);
            fs::create_dir_all(target.parent().unwrap()).unwrap();
            let text = text.replace("ENGINE", &engine);
            if fs::read_to_string(&target).ok().as_ref() != Some(&text) {
                fs::write(target, text).unwrap();
            }
        }
        fs::copy(own.join("../../Cargo.lock"), folder.join("Cargo.lock")).unwrap();
        let source = fs::read_to_string(folder.join("game/src/lib.rs")).unwrap();
        Self { folder, source }
    }

    fn build(&self, arguments: &[&str]) {
        let output = Command::new(env!("CARGO"))
            .current_dir(&self.folder)
            .args(["build", "-q", "--offline", "--target-dir", "target"])
            .args(arguments)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn edit(&self, changes: &[(&str, &str)]) {
        let mut text = self.source.clone();
        for (from, to) in changes {
            assert!(text.contains(from), "the sample has no {from}");
            text = text.replace(from, to);
        }
        fs::write(self.folder.join("game/src/lib.rs"), text).unwrap();
        self.build(&["-p", "game"]);
    }

    fn program(&self) -> PathBuf {
        self.folder
            .join(format!("target/debug/host{}", env::consts::EXE_SUFFIX))
    }

    fn host(&self) -> Host {
        let (prefix, suffix) = (env::consts::DLL_PREFIX, env::consts::DLL_SUFFIX);
        let mut process = Command::new(self.program())
            .arg(self.folder.join(format!("target/debug/{prefix}game{suffix}")))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut host = Host {
            input: process.stdin.take().unwrap(),
            output: BufReader::new(process.stdout.take().unwrap()),
            process,
        };
        assert_eq!(host.read(), "ready");
        host
    }
}

impl Host {
    fn read(&mut self) -> String {
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        line.trim_end().into()
    }

    fn ask(&mut self, command: &str) -> String {
        writeln!(self.input, "{command}").unwrap();
        self.read()
    }

    fn expect(&mut self, command: &str, answer: &str) {
        assert_eq!(self.ask(command), answer, "{command}");
    }

    fn leave(mut self) {
        drop(self.input);
        assert!(self.process.wait().unwrap().success());
    }
}

const SAME: &str = "migrated [] removed []";

#[test]
fn a_running_project_takes_every_kind_of_edit() {
    let sample = Sample::new();
    sample.build(&[]);

    let mut steady = sample.host();
    steady.expect("run 105", "ran");
    let mut host = sample.host();
    host.expect("run 5", "ran");
    let memory = host.ask("memory");
    host.expect("reload 100", "reloaded");
    assert_eq!(host.ask("hash"), steady.ask("hash"));
    assert_eq!(host.ask("memory"), memory);
    steady.leave();

    sample.edit(&[("score.points += 1", "score.points += 1000")]);
    host.expect("wait", SAME);
    host.expect("run 2", "ran");
    host.expect("resource Score", r#"{"bonus":7,"points":2105}"#);

    sample.edit(&[
        ("points: u32,\n    bonus: u32,", "bonus: u32,\n    points: u32,"),
        (
            "speed: f32,\n    name: String,",
            "name: String,\n    weight: f64,\n    speed: i32,",
        ),
        (
            "Body { height, speed, name }",
            "Body { height, name, weight, speed }",
        ),
        ("speed: 1.0,", "speed: 1, weight: 2.0,"),
        ("body.speed * random.unit()", "body.weight as f32"),
        ("body.speed *= 0.999", "body.weight += 0.5"),
    ]);
    host.expect("wait", "migrated [game::Body game::Score] removed []");
    host.expect("resource Score", r#"{"bonus":7,"points":2105}"#);
    let body = host.ask("first Body");
    assert!(
        body.contains(r#""name":"body 0","speed":0,"weight":0.0"#),
        "{body}"
    );
    host.expect("run 2", "ran");
    assert!(host.ask("first Body").contains(r#""weight":1.0"#));

    sample.edit(&[("score.points += 1", "panic!(\"planted\")")]);
    host.expect("wait", "migrated [game::Body game::Score] removed []");
    host.expect("run 1", "error reload.panic game::fall: planted");

    sample.edit(&[(".component::<Spark>()", "")]);
    let refused = host.ask("wait");
    assert!(refused.starts_with("error reload.unregistered_type"), "{refused}");
    host.expect("run 1", "error reload.panic game::fall: planted");

    sample.edit(&[
        ("    life: u32,", "    life: u32,\n    owner: Entity,"),
        ("Spark { life }", "Spark { life, owner }"),
        (
            "Spark { life: 9 }",
            "Spark { life: 9, owner: Entity::from_bits(1 << 32).unwrap() }",
        ),
    ]);
    let refused = host.ask("wait");
    assert!(
        refused.starts_with("error reflect.no_default game::Spark: owner"),
        "{refused}"
    );

    sample.edit(&[
        ("commands.spawn((Spark { life: 9 },));", ""),
        ("mut sparks: Query<(Entity, &mut Spark)>", "mut sparks: Query<(Entity, &mut Body)>"),
        ("spark.life -= 1;", ""),
        ("spark.life == 0", "spark.height < 0.0"),
        ("struct Spark {\n    life: u32,\n}\nreflect!(struct Spark { life });\nimpl Component for Spark {}", ""),
        (".component::<Spark>()", ""),
    ]);
    host.expect("wait", "migrated [] removed [game::Spark]");
    host.expect("run 3", "ran");
    host.leave();

    sample.edit(&[]);
    sample.build(&["-p", "host", "--features", "shipping"]);
    let shipped = Command::new(sample.program()).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&shipped.stdout).trim_end(), "shipped 509");
}
