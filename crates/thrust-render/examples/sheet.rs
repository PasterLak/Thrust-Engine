#![allow(unsafe_code)]

mod support;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicU32, Ordering};
use support::{SIZE, Stage, Timing, colored, difference, floor};
use thrust_asset::save_png;
use thrust_core::math::{Affine2, Affine3A, Vec2, vec2};
use thrust_core::{Error, Result};
use thrust_gpu::ImageId;
use thrust_render::{
    Align, Canvas, Instance, MeshId, Motion, SceneDesc, Settings, Shape, Sheet, Sprite, Style, Visibility,
};

const SPRITES: usize = 10_000;
const FRAMES: u32 = 120;
const PAPER: [u8; 4] = [24, 28, 36, 255];
const INK: [u8; 4] = [240, 240, 230, 255];
const ARABIC: &[u8] = include_bytes!("../../thrust-text/tests/fonts/arabic.ttf");
const DEVANAGARI: &[u8] = include_bytes!("../../thrust-text/tests/fonts/devanagari.ttf");
const GREETING: &str = "السلام عليكم नमस्ते";
const WORDS: &str = "Fjord & Äpfel 0123 @%g{S}?";

const LINE: &str =
    "The quick brown fox jumps over 13 lazy dogs & rests; pack my box with five dozen liquor jugs, please";
const LETTERS: usize = 10_000;

static ALLOCATIONS: AtomicU32 = AtomicU32::new(0);

struct Counting;

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn expect(holds: bool, reason: &'static str) -> Result<()> {
    if holds {
        println!("ok {reason}");
        return Ok(());
    }
    Err(Error::new("sheet.example", format!("failed: {reason}")))
}

fn full() -> [f32; 4] {
    [0.0, 0.0, SIZE[0] as f32, SIZE[1] as f32]
}

fn hero() -> Vec<u8> {
    const ROWS: [&[u8; 8]; 8] = [
        b"..rrrr..",
        b".rrrrrr.",
        b".swsws..",
        b".ssssss.",
        b"..ssss..",
        b".bbybbb.",
        b"s.bbbb.s",
        b"..k..k..",
    ];
    let color = |letter: &u8| match letter {
        b'r' => [120, 60, 170, 255],
        b's' => [240, 190, 150, 255],
        b'w' => [30, 30, 40, 255],
        b'b' => [40, 140, 130, 255],
        b'y' => [250, 210, 60, 255],
        b'k' => [70, 45, 30, 255],
        _ => [0; 4],
    };
    ROWS.iter().flat_map(|row| row.iter().flat_map(color)).collect()
}

fn swarm(sheet: &mut Sheet, picture: ImageId, time: f32) {
    for index in 0..SPRITES {
        let turn = index as f32 * 2.399_963;
        let reach = (index as f32 / SPRITES as f32).sqrt() * 640.0;
        let place = vec2(640.0, 360.0) + Vec2::from_angle(turn + time * 0.2) * reach;
        sheet.sprite(&Sprite {
            turn: turn + time,
            crisp: true,
            ..Sprite::new(picture, [place.x - 8.0, place.y - 8.0, 16.0, 16.0])
        });
    }
}

fn write_page(sheet: &mut Sheet) {
    let style = Style {
        size: 14.0,
        ..Style::default()
    };
    sheet.rect(full(), PAPER);
    for index in 0..LETTERS / LINE.len() {
        let place = [
            10.0 + (index % 2) as f32 * 635.0,
            16.0 + (index / 2) as f32 * 14.0,
        ];
        sheet.text(LINE, place, &style);
    }
}

fn speed(stage: &mut Stage, picture: ImageId) -> Result<()> {
    let mut empty = Timing::default();
    for frame in 0..FRAMES {
        stage.draw((frame > 20).then_some(&mut empty))?;
    }
    let unused = !empty.passes.iter().any(|(name, _)| *name == "sheet");
    expect(unused, "an empty sheet adds no pass")?;
    let mut timing = Timing::default();
    let mut before = 0;
    for frame in 0..FRAMES {
        if frame == 30 {
            before = ALLOCATIONS.load(Ordering::Relaxed);
        }
        if frame == 40 {
            let made = ALLOCATIONS.load(Ordering::Relaxed) - before;
            expect(made == 0, "no allocation per frame")?;
        }
        let time = stage.time();
        let sheet = stage.renderer.sheet();
        swarm(sheet, picture, time);
        sheet.text(WORDS, [20.0, 700.0], &Style::default());
        sheet.text(GREETING, [20.0, 660.0], &Style::default());
        stage.draw((frame > 60).then_some(&mut timing))?;
    }
    println!("{SPRITES} turning sprites and a line of text");
    timing.report(&["sheet"]);
    println!("an empty sheet");
    empty.report(&[]);
    let mut page = Timing::default();
    for frame in 0..FRAMES {
        write_page(stage.renderer.sheet());
        stage.draw((frame > 30).then_some(&mut page))?;
    }
    println!("a page of {LETTERS} small letters");
    page.report(&["sheet"]);
    write_page(stage.renderer.sheet());
    stage.picture("page")?;
    let time = stage.time();
    swarm(stage.renderer.sheet(), picture, time);
    stage.picture("swarm")?;
    Ok(())
}

fn sharpness(stage: &mut Stage, font: &[u8]) -> Result<()> {
    for (size, limit) in [(14.0, 2.0), (40.0, 1.0), (110.0, 1.0), (400.0, 1.0)] {
        let mut canvas = Canvas::new(font, SIZE)?;
        canvas.clear(PAPER);
        canvas.text(WORDS, [30.0, 500.0], size, INK);
        let wanted: Vec<u8> = canvas
            .pixels()
            .iter()
            .flat_map(|pixel| pixel.to_le_bytes())
            .collect();
        let style = Style {
            size,
            color: INK,
            ..Style::default()
        };
        let sheet = stage.renderer.sheet();
        sheet.rect(full(), PAPER);
        let mut pen = 30.0;
        for letter in WORDS.chars() {
            let mut bytes = [0; 4];
            let letter: &str = letter.encode_utf8(&mut bytes);
            sheet.text(letter, [f32::round(pen), 500.0], &style);
            pen += sheet.width(letter, &style);
        }
        let found = stage.picture(&format!("text-{size}"))?;
        save_png(
            &stage.folder.join(format!("text-{size}-wanted.png")),
            SIZE,
            &wanted,
        )?;
        let area: Vec<bool> = wanted.chunks(4).map(|pixel| pixel[..3] != PAPER[..3]).collect();
        let apart = difference(&found, &wanted, &area) / 2.55;
        println!("text of {size} pixels: {apart:.2} % off a letter drawn at that size");
        expect(apart < limit, "text matches a font drawn at its size")?;
    }
    Ok(())
}

fn scripts(stage: &mut Stage, font: &[u8]) -> Result<()> {
    let mut canvas = Canvas::new(font, SIZE)?;
    canvas.add_font(ARABIC)?;
    canvas.add_font(DEVANAGARI)?;
    canvas.clear(PAPER);
    canvas.text(GREETING, [30.0, 400.0], 120.0, INK);
    let wanted: Vec<u8> = canvas
        .pixels()
        .iter()
        .flat_map(|pixel| pixel.to_le_bytes())
        .collect();
    let style = Style {
        size: 120.0,
        color: INK,
        ..Style::default()
    };
    let sheet = stage.renderer.sheet();
    sheet.rect(full(), PAPER);
    sheet.text(GREETING, [30.0, 400.0], &style);
    let apart = (sheet.width(GREETING, &style) - canvas.width(GREETING, 120.0)).abs();
    expect(apart < 0.1, "joined scripts are as wide in a canvas")?;
    let found = stage.picture("scripts")?;
    let area: Vec<bool> = wanted.chunks(4).map(|pixel| pixel[..3] != PAPER[..3]).collect();
    let apart = difference(&found, &wanted, &area) / 2.55;
    println!("joined scripts: {apart:.2} % off a canvas with whole pixel places");
    expect(apart < 5.0, "joined scripts look like in a canvas")
}

fn outline(stage: &mut Stage) -> Result<()> {
    let style = Style {
        size: 300.0,
        color: [255; 4],
        outline: 10.0,
        edge: [255, 0, 0, 255],
        ..Style::default()
    };
    let sheet = stage.renderer.sheet();
    sheet.rect(full(), [0, 0, 0, 255]);
    sheet.text("l", [600.0, 500.0], &style);
    let pixels = stage.picture("outline")?;
    for row in [350, 400, 450] {
        let first = (row * SIZE[0] * 4) as usize;
        let line = pixels[first..first + SIZE[0] as usize * 4].chunks(4);
        let edge: f32 = line
            .map(|pixel| f32::from(pixel[0].abs_diff(pixel[1])) / 255.0)
            .sum();
        println!("outline of {edge:.1} pixels");
        expect(
            (edge - 20.0).abs() < 0.6,
            "an outline has its width on both sides",
        )?;
    }
    Ok(())
}

fn order(stage: &mut Stage) -> Result<()> {
    let sheet = stage.renderer.sheet();
    sheet.rect(full(), PAPER);
    for index in 0..3000 {
        let color = if index % 2 == 0 {
            [255, 0, 0, 255]
        } else {
            [0, 0, 255, 255]
        };
        sheet.rect([100.0, 100.0, 400.0, 400.0], color);
    }
    sheet.rect([100.0, 100.0, 400.0, 400.0], [0, 200, 0, 255]);
    sheet.clip(Some([700.0, 100.0, 50.0, 50.0]));
    sheet.rect([600.0, 0.0, 400.0, 400.0], [255; 4]);
    let pixels = stage.picture("order")?;
    let at = |x: u32, y: u32| {
        let first = ((y * SIZE[0] + x) * 4) as usize;
        [pixels[first], pixels[first + 1], pixels[first + 2]]
    };
    let covered = (100..500).all(|x| at(x, 100 + (x * 7) % 400) == [0, 200, 0]);
    expect(
        covered && at(99, 300) == PAPER[..3],
        "later marks lie over earlier ones",
    )?;
    let clipped = at(700, 100) == [255; 3] && at(749, 149) == [255; 3];
    let outside = at(699, 120) == PAPER[..3] && at(750, 120) == PAPER[..3];
    expect(clipped && outside, "a clip cuts at its edge")
}

fn boxes(stage: &mut Stage) -> Result<()> {
    let sheet = stage.renderer.sheet();
    sheet.rect(full(), [0, 0, 0, 255]);
    for (left, width) in [(100.0, 0.0), (200.0, 0.25), (300.3, 0.25), (400.0, 1.0)] {
        sheet.rect([left, 100.0, width, 100.0], [255; 4]);
    }
    let ink = [255, 0, 0, 255];
    sheet.shape(&Shape {
        place: [600.5, 100.5, 200.0, 100.0],
        border: 3.0,
        color: [255, 255, 255, 0],
        edge: ink,
        ..Shape::default()
    });
    let pixels = stage.picture("boxes")?;
    let row = &pixels[(150 * SIZE[0] * 4) as usize..][..SIZE[0] as usize * 4];
    let light = |from: usize| -> f32 {
        let part = row[from * 4 - 40..from * 4 + 40].chunks(4);
        part.map(|pixel| f32::from(pixel[0]) / 255.0).sum()
    };
    let found = [100, 200, 300, 400].map(light);
    println!("bars of 0, 0.25, 0.25 and 1 pixel cover {found:.2?}");
    let near = found.iter().zip([0.0, 0.25, 0.25, 1.0]);
    expect(
        near.into_iter()
            .all(|(found, wanted)| (found - wanted).abs() < 0.02),
        "a thin bar is as strong as it is wide",
    )?;
    let frame = row[590 * 4..810 * 4].chunks(4);
    expect(
        frame.into_iter().all(|pixel| pixel[1] == 0 && pixel[2] == 0),
        "the color of an empty box does not reach its border",
    )
}

fn paragraphs(stage: &mut Stage) -> Result<()> {
    const STORY: &str = "The harbour wakes before the sun does: nets, ropes and a well-worn kettle.\n\nBy noon it sleeps again.";
    const SPEECH: &str = "السلام عليكم नमस्ते السلام عليكم السلام عليكم नमस्ते السلام عليكم";
    let style = Style {
        size: 22.0,
        ..Style::default()
    };
    let columns = [
        (STORY, Align::Start),
        (STORY, Align::Middle),
        (STORY, Align::End),
        (SPEECH, Align::Start),
    ];
    let mut before = 0;
    for frame in 0..20 {
        if frame == 10 {
            before = ALLOCATIONS.load(Ordering::Relaxed);
        }
        let sheet = stage.renderer.sheet();
        for (text, align) in columns {
            sheet.paragraph(text, [20.0, 20.0, 260.0], align, &style);
        }
        stage.draw(None)?;
    }
    let made = ALLOCATIONS.load(Ordering::Relaxed) - before;
    expect(made == 0, "a paragraph allocates nothing per frame")?;
    let sheet = stage.renderer.sheet();
    sheet.rect(full(), PAPER);
    for (index, (text, align)) in columns.into_iter().enumerate() {
        let left = 40.0 + index as f32 * 300.0;
        let size = sheet.measure(text, 260.0, &style);
        sheet.rect([left, 60.0, 260.0, size.y], [50, 60, 80, 255]);
        let drawn = sheet.paragraph(text, [left, 60.0, 260.0], align, &style);
        expect(drawn == size, "a paragraph is as large as it was measured")?;
    }
    let pixels = stage.picture("paragraphs")?;
    let outside = pixels.chunks(4).enumerate().filter(|(index, pixel)| {
        let x = index % SIZE[0] as usize;
        let column = (0..4).any(|column| (38 + column * 300..302 + column * 300).contains(&x));
        !column && pixel[..3] != PAPER[..3]
    });
    expect(outside.count() == 0, "a paragraph keeps to its column")
}

fn showcase(stage: &mut Stage, picture: ImageId) -> Result<()> {
    let sheet = stage.renderer.sheet();
    let title = Style {
        size: 64.0,
        outline: 3.0,
        ..Style::default()
    };
    sheet.text("Thrust 2D", [60.0, 100.0], &title);
    sheet.shape(&Shape {
        place: [60.0, 140.0, 420.0, 260.0],
        radius: 18.0,
        border: 2.0,
        color: [20, 26, 40, 220],
        edge: [120, 170, 255, 255],
        ..Shape::default()
    });
    let small = Style {
        size: 18.0,
        ..Style::default()
    };
    sheet.text("Health\nEnergy\nShield", [84.0, 180.0], &small);
    for (row, share) in [0.8, 0.45, 0.65].into_iter().enumerate() {
        let top = 168.0 + row as f32 * 24.0;
        let color = [[220, 70, 60, 255], [240, 190, 50, 255], [70, 160, 240, 255]][row];
        for (width, color) in [(280.0, [50, 56, 70, 255]), (280.0 * share, color)] {
            sheet.shape(&Shape {
                place: [170.0, top, width, 12.0],
                radius: 6.0,
                color,
                ..Shape::default()
            });
        }
    }
    for index in 0..4 {
        let left = 84.0 + index as f32 * 94.0;
        sheet.sprite(&Sprite {
            crisp: true,
            turn: index as f32 * 0.3,
            ..Sprite::new(picture, [left, 280.0, 80.0, 80.0])
        });
    }
    sheet.look(Affine2::from_scale_angle_translation(
        Vec2::splat(3.0),
        -0.25,
        vec2(760.0, 420.0),
    ));
    sheet.text("sharp at any scale", [0.0, 0.0], &small);
    sheet.line(vec2(0.0, 6.0), vec2(140.0, 6.0), 2.0, [255, 210, 40, 255]);
    sheet.circle(vec2(70.0, 30.0), 12.0, [90, 220, 140, 255]);
    stage.picture("showcase")?;
    Ok(())
}

fn main() -> Result<()> {
    let mut stage = Stage::new("sheet")?;
    if std::env::args().any(|argument| argument == "--simple") {
        stage.renderer.apply(&mut stage.gpu, Settings::simple())?;
    }
    stage.load(&SceneDesc {
        materials: vec![colored([0.4; 3], 0.9)],
        meshes: vec![floor(0, 40.0)],
        instances: vec![Instance {
            mesh: MeshId(0),
            transform: Affine3A::IDENTITY,
            visibility: Visibility::Solid,
            motion: Motion::Still,
        }],
        ..SceneDesc::default()
    })?;
    let font = thrust_platform::system_font();
    let font = font.ok_or_else(|| Error::new("sheet.font", "no system font"))?;
    for font in [&font, ARABIC, DEVANAGARI] {
        stage.renderer.sheet().add_font(font)?;
    }
    let picture = stage.renderer.load_picture(&mut stage.gpu, [8, 8], &hero())?;
    speed(&mut stage, picture)?;
    sharpness(&mut stage, &font)?;
    scripts(&mut stage, &font)?;
    outline(&mut stage)?;
    order(&mut stage)?;
    boxes(&mut stage)?;
    paragraphs(&mut stage)?;
    showcase(&mut stage, picture)?;
    stage.renderer.drop_picture(&mut stage.gpu, picture);
    stage.finish()
}
