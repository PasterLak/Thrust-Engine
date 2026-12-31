use std::time::Instant;
use thrust_counting::allocations_here;
use thrust_render::{Align, Sheet, Style};

const ARABIC: &[u8] = include_bytes!("../../thrust-text/tests/fonts/arabic.ttf");

fn prepared() -> Option<(Sheet, [String; 2])> {
    let font = thrust_platform::system_font()?;
    let mut sheet = Sheet::default();
    sheet.add_font(&font).ok()?;
    sheet.add_font(ARABIC).ok()?;
    let latin = "The harbour wakes before the sun does: nets, ropes and a kettle. ".repeat(4);
    Some((sheet, [latin, "السلام عليكم ".repeat(20)]))
}

#[test]
fn known_text_is_laid_out_without_an_allocation() {
    let Some((mut sheet, texts)) = prepared() else {
        return;
    };
    let style = Style::default();
    let fill = |sheet: &mut Sheet| {
        for text in &texts {
            sheet.paragraph(text, [0.0, 0.0, 260.0], Align::Start, &style);
            sheet.label(text, [0.0, 0.0, 100.0], Align::Start, &style);
        }
    };
    while sheet.count() <= 1 << 14 {
        fill(&mut sheet);
    }
    let before = allocations_here();
    fill(&mut sheet);
    assert_eq!(allocations_here(), before);
}

#[test]
#[ignore = "measurement"]
fn cost_of_known_text() {
    let Some((mut sheet, texts)) = prepared() else {
        return;
    };
    let style = Style::default();
    for text in &texts {
        let letters = text.chars().count();
        let mut times: Vec<f64> = (0..15)
            .map(|_| {
                let start = Instant::now();
                for _ in 0..1000 {
                    sheet.measure(text, 260.0, &style);
                }
                start.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        times.sort_by(f64::total_cmp);
        println!(
            "{letters} letters: {:.1} us, {:.1} to {:.1}",
            times[7], times[0], times[14]
        );
    }
}
