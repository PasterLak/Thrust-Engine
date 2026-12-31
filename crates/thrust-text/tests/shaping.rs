use thrust_core::Result;
use thrust_text::{Setter, Sign, is_simple};

const ARABIC: &[u8] = include_bytes!("fonts/arabic.ttf");
const DEVANAGARI: &[u8] = include_bytes!("fonts/devanagari.ttf");
const REFERENCE: &str = include_str!("fonts/reference.tsv");

fn setter() -> Result<Setter> {
    let mut setter = Setter::default();
    setter.add_font(ARABIC)?;
    setter.add_font(DEVANAGARI)?;
    Ok(setter)
}

fn signs(setter: &mut Setter, font: usize, text: &str) -> Result<Vec<Sign>> {
    let line = setter.line(font, text)?;
    Ok((line.first..line.first + line.count)
        .map(|index| setter.sign(index))
        .collect())
}

#[test]
fn arabic_and_hindi_match_harfbuzz() -> Result<()> {
    let mut setter = setter()?;
    let mut count = 0;
    for row in REFERENCE.lines() {
        let [font, text, em, glyphs] = row.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{row}");
        };
        let em: f32 = em.parse().unwrap();
        let own = usize::from(font == "devanagari.ttf");
        let digits = text.contains('٣');
        let found = signs(&mut setter, own, text)?;
        let mut pen = 0.0;
        let mut wanted: Vec<_> = glyphs
            .split(' ')
            .map(|glyph| {
                let parts: Vec<f32> = glyph.split(',').map(|part| part.parse().unwrap()).collect();
                let [glyph, advance, x, y] = parts[..] else {
                    panic!("{row}");
                };
                let sign = (glyph as u16, [pen + x / em, -y / em]);
                pen += advance / em;
                sign
            })
            .collect();
        if digits {
            wanted[..3].reverse();
        }
        assert_eq!(found.len(), wanted.len(), "{text}");
        for (index, (sign, (glyph, place))) in found.iter().zip(wanted).enumerate() {
            assert_eq!(
                (usize::from(sign.font), sign.glyph),
                (own, glyph),
                "{text} {index}"
            );
            let away = [0, 1].map(|side| (sign.place[side] - place[side]).abs());
            assert!(
                digits && index < 3 || away.iter().all(|away| *away < 1e-4),
                "{text} {index}"
            );
        }
        assert!((setter.line(own, text)?.width - pen).abs() < 1e-4);
        count += 1;
    }
    assert_eq!(count, 9);
    Ok(())
}

#[test]
fn mixed_directions_take_their_own_order_and_font() -> Result<()> {
    let mut setter = setter()?;
    let text = "नमस्ते السلام नमस्ते";
    let line = setter.line(0, text)?;
    assert!(!line.from_right);
    let found = signs(&mut setter, 0, text)?;
    let fonts: Vec<u16> = found
        .iter()
        .map(|sign| sign.font)
        .filter(|font| *font == 0)
        .collect();
    assert!(fonts.len() >= 5 && found.first().is_some_and(|sign| sign.font == 1));
    let arabic: Vec<u32> = found
        .iter()
        .filter(|sign| sign.font == 0)
        .map(|sign| sign.letter)
        .collect();
    let arabic = &arabic[..6];
    assert!(arabic.is_sorted_by(|one, two| one >= two), "{arabic:?}");
    assert!(setter.line(0, "السلام नमस्ते")?.from_right);
    Ok(())
}

#[test]
fn lines_are_kept_and_the_store_has_a_limit() -> Result<()> {
    let mut setter = setter()?;
    let line = setter.line(0, "السلام")?;
    assert_eq!(setter.line(0, "السلام")?, line);
    for index in 0..5000 {
        let made = setter.line(0, &format!("السلام {index}"))?;
        assert!(made.first + made.count < (1 << 15) + 100);
    }
    assert_eq!(setter.line(0, "")?.count, 0);
    assert!(setter.line(0, &"ا".repeat(1 << 14)).is_err());
    Ok(())
}

#[test]
fn plain_scripts_need_no_shaping() {
    assert!(
        [
            "Hello",
            "Привет, мир",
            "Ελλάδα",
            "你好",
            "こんにちは",
            "한국어",
            "…"
        ]
        .iter()
        .all(|text| is_simple(text))
    );
    assert!(
        ["سلام", "हिन्दी", "שלום", "ไทย", "e\u{301}", "မြန်မာ"]
            .iter()
            .all(|text| !is_simple(text))
    );
}

#[test]
fn broken_fonts_are_errors() {
    let mut setter = Setter::default();
    assert!(setter.line(0, "سلام").is_err());
    for bytes in [
        &[][..],
        &[0; 40],
        &ARABIC[..3000],
        b"ttcf\0\0\0\0\0\0\0\x01\xff\xff\xff\xff",
    ] {
        assert!(setter.add_font(bytes).is_err());
    }
}

#[test]
#[ignore = "benchmark"]
fn bench_shaping() {
    let lines: Vec<String> = (0..100)
        .map(|index| format!("السلام عليكم नमस्ते {index}"))
        .collect();
    let set = |setter: &mut Setter| {
        for line in &lines {
            setter.line(0, line).unwrap();
        }
    };
    thrust_counting::bench_fresh("text/shape 100 new lines", || setter().unwrap(), set);
    let mut known = setter().unwrap();
    thrust_counting::bench("text/shape 100 known lines", || set(&mut known));
}

#[test]
fn tabs_are_wide_and_other_controls_take_no_place() -> Result<()> {
    let mut setter = setter()?;
    let [plain, space, tab, end] = ["سلام", "سلام سلام", "سلام\tسلام", "سلام\r"].map(|text| setter.line(0, text));
    let (plain, space) = (plain?.width, space?.width);
    let gap = space - plain * 2.0;
    assert!(gap > 0.05);
    assert!((tab?.width - plain * 2.0 - gap * 4.0).abs() < 1e-4);
    assert!((end?.width - plain).abs() < 1e-4);
    Ok(())
}

#[test]
fn a_line_can_take_the_direction_of_its_paragraph() -> Result<()> {
    let mut setter = setter()?;
    let text = "नमस्ते السلام";
    let last = |setter: &Setter, line: thrust_text::Line| setter.sign(line.first + line.count - 1).font;
    let own = setter.line(0, text)?;
    assert_eq!((own.from_right, last(&setter, own)), (false, 0));
    let turned = setter.directed(0, text, Some(true))?;
    assert_eq!((turned.from_right, last(&setter, turned)), (true, 1));
    assert_eq!(setter.line(0, text)?, own);
    Ok(())
}
