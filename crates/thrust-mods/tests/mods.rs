#![allow(clippy::unwrap_used)]

use std::time::Instant;
use thrust_core::Error;
use thrust_mods::{Mod, ModLimits};

const ROOM: &str = r#"(memory (export "memory") 1)
(func (export "room") (param i32) (result i32) (i32.const 1024))"#;

const LOUD: &str = r#"(global $calls (mut i32) (i32.const 0))
(func (export "loud") (param $at i32) (param $length i32) (result i64)
  (local $index i32)
  (global.set $calls (i32.add (global.get $calls) (i32.const 1)))
  (block $end (loop $next
    (br_if $end (i32.ge_u (local.get $index) (local.get $length)))
    (i32.store8 (i32.add (local.get $at) (local.get $index))
      (i32.and (i32.load8_u (i32.add (local.get $at) (local.get $index))) (i32.const 223)))
    (local.set $index (i32.add (local.get $index) (i32.const 1)))
    (br $next)))
  (i64.or (i64.shl (i64.extend_i32_u (local.get $at)) (i64.const 32)) (i64.extend_i32_u (local.get $length))))
(func (export "calls") (param i32 i32) (result i64)
  (i32.store8 (i32.const 0) (global.get $calls))
  (i64.const 1))"#;

fn load(body: &str) -> Result<Mod, Error> {
    let code = wat::parse_str(format!("(module {body})")).unwrap();
    Mod::load(&code, ModLimits::default())
}

fn answers(result: &str) -> Mod {
    let body = format!(r#"{ROOM} (func (export "go") (param i32 i32) (result i64) {result})"#);
    load(&body).unwrap()
}

#[test]
fn a_mod_takes_bytes_keeps_its_state_and_gives_bytes() {
    let mut loud = load(&format!("{ROOM} {LOUD}")).unwrap();
    assert!(loud.has("loud") && !loud.has("quiet") && !loud.has("room"));
    assert_eq!(loud.call("loud", b"abc").unwrap(), b"ABC");
    assert_eq!(loud.call("loud", b"").unwrap(), b"");
    assert_eq!(loud.call("calls", b"").unwrap(), [2]);
    assert_eq!(loud.call("quiet", b"").unwrap_err().code, "mods.no_function");
    assert!(!loud.is_stopped());
}

#[test]
fn a_mod_gets_nothing_from_outside() {
    for (module, name) in [("wasi_snapshot_preview1", "path_open"), ("env", "print")] {
        let body = format!(r#"(import "{module}" "{name}" (func (param i32))) {ROOM}"#);
        let error = load(&body).err().unwrap();
        assert_eq!(error.code, "mods.refused");
        assert!(error.message.contains(name), "{error}");
    }
    assert_eq!(load("").err().unwrap().code, "mods.refused");
    let small = ModLimits {
        code: 10,
        ..ModLimits::default()
    };
    assert_eq!(Mod::load(&[0; 11], small).err().unwrap().code, "mods.refused");
}

#[test]
fn a_mod_that_never_ends_is_stopped() {
    let begun = Instant::now();
    let mut endless = answers("(loop $again (br $again)) (i64.const 0)");
    assert_eq!(endless.call("go", b"").unwrap_err().code, "mods.too_long");
    assert!(endless.is_stopped());
    assert_eq!(endless.call("go", b"").unwrap_err().code, "mods.stopped");
    let start = format!("{ROOM} (func $begin (loop $again (br $again))) (start $begin)");
    assert_eq!(load(&start).err().unwrap().code, "mods.too_long");
    let mut deep = load(&format!(
        r#"{ROOM} (func $go (export "go") (param i32 i32) (result i64) (call $go (i32.const 0) (i32.const 0)))"#
    ))
    .unwrap();
    assert!(deep.call("go", b"").is_err());
    assert!(begun.elapsed().as_secs() < 20);
}

#[test]
fn memory_has_a_limit_and_places_are_checked() {
    let mut greedy = answers(
        "(i32.store8 (i32.const 0) (i32.add (memory.grow (i32.const 100)) (i32.const 0)))
         (i32.store8 (i32.const 1) (memory.grow (i32.const 1000))) (i64.const 2)",
    );
    assert_eq!(greedy.call("go", b"").unwrap(), [1, 255]);
    assert!(load(r#"(memory (export "memory") 1000)"#).is_err());
    for answer in ["0xFFFFFFFFFFFFFFFF", "0x0000FFFF00000002", "0x00000000FFFFFFFF"] {
        let mut liar = answers(&format!("(i64.const {answer})"));
        assert_eq!(liar.call("go", b"").unwrap_err().code, "mods.failed");
    }
    let mut full = answers("(i64.const 0)");
    assert_eq!(full.call("go", &[7; 70_000]).unwrap_err().code, "mods.failed");
    assert_eq!(
        answers("unreachable").call("go", b"").unwrap_err().code,
        "mods.failed"
    );
}

#[test]
fn harmed_code_never_hurts_the_game() {
    let text = format!("(module {ROOM} {LOUD})");
    let code = wat::parse_str(text).unwrap();
    thrust_counting::harm(&code, 300, 64 << 20, |harmed| {
        if let Ok(mut harmed) = Mod::load(harmed, ModLimits::default()) {
            let _ = harmed.call("loud", b"abc");
        }
    });
}

#[test]
#[ignore = "benchmark"]
fn bench_mods() {
    let mut loud = load(&format!("{ROOM} {LOUD}")).unwrap();
    let most = |run: &mut dyn FnMut()| {
        let times = (0..200).map(|_| {
            let begun = Instant::now();
            run();
            begun.elapsed().as_secs_f64() * 1e6
        });
        let mut times: Vec<_> = times.collect();
        times.sort_unstable_by(f64::total_cmp);
        times[100]
    };
    let small = most(&mut || assert_eq!(loud.call("loud", b"abc").unwrap().len(), 3));
    let long = [b'a'; 10_000];
    let large = most(&mut || assert_eq!(loud.call("loud", &long).unwrap().len(), 10_000));
    let limit = most(&mut || {
        let mut endless = answers("(loop $again (br $again)) (i64.const 0)");
        assert!(endless.call("go", b"").is_err());
    });
    let fill = "(drop (memory.grow (i32.const 255)))
        (loop $again (memory.fill (i32.const 0) (i32.const 1) (i32.const 16777216)) (br $again)) (i64.const 0)";
    let wide = most(&mut || assert!(answers(fill).call("go", b"").is_err()));
    let many: String = (0..100_000)
        .map(|_| "(func (result i32) (i32.const 7))")
        .collect();
    let many = wat::parse_str(format!("(module {ROOM} {many})")).unwrap();
    let begun = Instant::now();
    Mod::load(&many, ModLimits::default()).unwrap();
    let load = begun.elapsed().as_secs_f64() * 1e6;
    println!("mods/stopped while filling memory: {wide:.2} us");
    println!("mods/load {} kB: {load:.2} us", many.len() >> 10);
    println!("mods/3 bytes: {small:.2} us");
    println!("mods/10 000 bytes: {large:.2} us");
    println!("mods/stopped at the limit: {limit:.2} us");
}
