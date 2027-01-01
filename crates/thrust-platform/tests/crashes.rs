#![cfg(not(target_family = "wasm"))]
#![allow(unsafe_code)]

use std::process::{Command, Stdio};
use thrust_platform::{CrashDesc, Crashes, trail};

const DESC: CrashDesc<'static> = CrashDesc {
    game: "Falling",
    version: "1.2",
    keep: 3,
};

fn deeper(depth: u64) -> u64 {
    let room = std::hint::black_box([depth; 512]);
    if depth == u64::MAX {
        0
    } else {
        deeper(depth + 1) + room[(depth % 512) as usize]
    }
}

#[test]
fn child() {
    let (Ok(way), Ok(folder)) = (std::env::var("FALL"), std::env::var("FALL_FOLDER")) else {
        return;
    };
    let Ok(crashes) = Crashes::watch_at(folder, DESC) else {
        panic!("not watched");
    };
    assert!(Crashes::watch_at("elsewhere", DESC).is_err());
    crashes.fact("graphics card", "Test 3000");
    (0..100).for_each(|step| trail(&format!("step {step}")));
    match way.as_str() {
        "panic" => panic!("the bridge broke"),
        "error" => crashes.failed(&thrust_core::Error::new("game.level", "level 7 is missing")),
        "memory" => unsafe { std::ptr::without_provenance_mut::<u8>(0x40).write_volatile(1) },
        "abort" => std::process::abort(),
        _ => println!("{}", deeper(0)),
    }
}

fn fall(way: &str, folder: &std::path::Path) {
    let Ok(own) = std::env::current_exe() else {
        panic!("no program");
    };
    let mut child = Command::new(own);
    child
        .args(["--exact", "child"])
        .env("FALL", way)
        .env("FALL_FOLDER", folder);
    let ended = child.stdout(Stdio::null()).stderr(Stdio::null()).status();
    assert_eq!(ended.is_ok_and(|ended| ended.success()), way == "error");
}

#[test]
fn every_way_to_fall_leaves_a_report() {
    let folder = std::env::temp_dir().join(format!("thrust-crashes-{}", std::process::id()));
    let mut ways = vec![
        ("panic", "the bridge broke"),
        ("error", "[game.level] level 7 is missing"),
    ];
    if cfg!(windows) {
        ways.push(("memory", "forbidden memory (0xc0000005)"));
        ways.push(("stack", "the stack is full"));
    }
    if cfg!(all(target_os = "linux", target_env = "gnu")) {
        ways.push(("memory", "forbidden memory (signal 11)"));
        ways.push(("stack", "the stack is full"));
        ways.push(("abort", "the program gave up (signal 6)"));
    }
    for (way, cause) in ways {
        assert!(!folder.exists() || std::fs::remove_dir_all(&folder).is_ok());
        for _ in 0..if way == "error" { 5 } else { 1 } {
            fall(way, &folder);
        }
        let files: Vec<_> = std::fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .flatten()
            .collect();
        assert_eq!(files.len(), if way == "error" { 3 } else { 1 }, "{way}");
        let text = std::fs::read_to_string(files[0].path()).unwrap_or_default();
        println!("{way}\n{text}");
        for part in [
            cause,
            "game: Falling 1.2",
            "graphics card: Test 3000",
            "step 99",
            "step 36",
        ] {
            assert!(text.contains(part), "{way}: {part}\n{text}");
        }
        assert!(!text.contains("step 35\n"));
        let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME"));
        assert!(home.is_ok_and(|home| !text.contains(&home)), "{text}");
        if way != "error" {
            assert!(
                text.contains("crashes"),
                "{way}: no own code in the stack\n{text}"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&folder);
}
