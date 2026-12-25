use super::Watch;
use crate::uptime;
use std::collections::VecDeque;
use std::fmt::Write;

pub const REPORTER: &str = "crash";
const LINES: usize = 64;
const LONGEST_LINE: usize = 240;
const LONGEST_STACK: usize = 24_000;

#[derive(Debug, Default)]
pub struct Trail(VecDeque<(f32, String)>);

fn cut(text: &str, most: usize) -> &str {
    let most = most.min(text.len());
    let end = (0..=most).rev().find(|end| text.is_char_boundary(*end));
    &text[..end.unwrap_or(0)]
}

impl Trail {
    pub fn add(&mut self, text: &str) {
        if self.0.len() == LINES {
            self.0.pop_front();
        }
        let line = cut(text, LONGEST_LINE).replace(['\n', '\r'], " ");
        self.0.push_back((uptime().as_secs_f32(), line));
    }
}

pub fn from_panic(stack: &str) -> String {
    let entry = |line: &str| {
        line.contains("begin_unwind")
            || line.contains("rust_begin_unwind")
            || line.contains("panic_handler")
            || line.contains("panic_fmt")
    };
    let last = stack
        .lines()
        .take(60)
        .enumerate()
        .filter(|(_, line)| entry(line))
        .last();
    let skip = last.map_or(0, |(index, _)| index + 1);
    stack
        .lines()
        .skip(skip)
        .fold(String::new(), |all, line| all + line + "\n")
}

fn without_name(text: String) -> String {
    let home = ["USERPROFILE", "HOME"].map(|name| std::env::var(name).unwrap_or_default());
    home.iter()
        .filter(|home| home.len() > 3)
        .fold(text, |text, home| {
            let text = text.replace(home.as_str(), "~");
            text.replace(&home.replace('\\', "/"), "~")
        })
}

pub fn tell(watch: &Watch, now: u64, cause: &str, stack: &str) -> String {
    let mut text = String::with_capacity(8192);
    let thread = std::thread::current();
    let kind = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    let _ = writeln!(text, "game: {}", watch.title);
    let _ = writeln!(
        text,
        "time: {now} seconds since 1970, {:.1} s after the start",
        uptime().as_secs_f32()
    );
    let _ = writeln!(
        text,
        "system: {} {}, {kind}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    let cores = std::thread::available_parallelism().map_or(0, std::num::NonZero::get);
    let _ = writeln!(text, "threads of the processor: {cores}");
    if let Ok(facts) = watch.facts.try_lock() {
        for (name, value) in facts.iter() {
            let _ = writeln!(text, "{name}: {}", cut(value, LONGEST_LINE));
        }
    }
    let _ = writeln!(text, "\n{cause}");
    if thread.name() != Some(REPORTER) {
        let name = thread.name().unwrap_or("without a name");
        let _ = writeln!(text, "in the thread {name}");
    }
    if let Ok(trail) = watch.trail.try_lock() {
        let _ = writeln!(text, "\nbefore it");
        for (time, line) in &trail.0 {
            let _ = writeln!(text, "{time:10.3} {line}");
        }
    }
    if !stack.is_empty() {
        let _ = writeln!(text, "\nstack\n{}", cut(stack, LONGEST_STACK));
    }
    without_name(text)
}
