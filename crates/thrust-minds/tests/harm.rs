use thrust_counting::harm_text;
use thrust_minds::read;

const GUARD: &str = "mind guard {
    when health < 20 until health > 80 { flee }
    choose { want 100 - food { eat } want tired * (2 + 1) { sleep } }
    repeat 2 { step wait 1 }
    if rich { buy } else if poor { beg } else { idle }
    walk(a, 2) # a note
}";

#[test]
fn damaged_minds_do_no_harm() {
    assert!(read(GUARD).is_ok());
    harm_text(GUARD, 20_000, 1 << 24, |text| {
        let _ = read(text);
    });
}

#[test]
fn deep_nesting_is_refused() {
    for (open, close) in [("repeat 2 { ", " }"), ("if 1 { ", " }")] {
        let text = format!("mind a {{ {}{} }}", open.repeat(100_000), close.repeat(100_000));
        assert!(read(&text).is_err());
    }
    for open in ["(", "-", "not ", "f("] {
        let text = format!("mind a {{ when {}1 {{ b }} }}", open.repeat(100_000));
        assert!(read(&text).is_err());
    }
}
