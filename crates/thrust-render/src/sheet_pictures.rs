use crate::frame::{FrameData, PushData};
use crate::sheet::{Shape, Sheet, Style};
use crate::{Align, Canvas, Renderer};
use std::path::Path;
use thrust_core::Result;
use thrust_core::bytemuck::{Zeroable, bytes_of};
use thrust_gpu::{
    Blend, BufferId, BufferKind, DrawPipeline, Drawing, Format, Gpu, GpuConfig, ImageDesc, ImageId,
    PipelineId,
};
use thrust_shader::{Compiler, Stage};

const SIZE: [u32; 2] = [640, 200];
const PAPER: [u8; 4] = [24, 28, 36, 255];
const ARABIC: &[u8] = include_bytes!("../../thrust-text/tests/fonts/arabic.ttf");
const WORDS: &str = "The harbour wakes before the sun does: nets, ropes and a well-worn kettle.";
const SPEECH: &str = "السلام عليكم السلام عليكم السلام عليكم";

struct Table {
    gpu: Gpu,
    sheet: Sheet,
    plain: PipelineId,
    target: ImageId,
    frame: BufferId,
    readback: BufferId,
}

fn table() -> Option<Table> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let codes = Compiler::new(&root, &Renderer::shader_folder()).and_then(|compiler| {
        compiler.compile_all(&[
            ("sheet_vertex", Stage::Vertex),
            ("sheet_fragment", Stage::Fragment),
        ])
    });
    let gpu = Gpu::new(GpuConfig { validation: false }, None::<&thrust_platform::Window>);
    let (Ok(codes), Ok(gpu)) = (codes, gpu) else {
        println!("skipped, no shader compiler or no GPU");
        return None;
    };
    println!("drawn by {}", gpu.caps().name);
    Some(lay(gpu, &codes).expect("table"))
}

fn lay(mut gpu: Gpu, codes: &[Vec<u32>]) -> Result<Table> {
    let color = Format::Rgba8Unorm;
    let plain = gpu.create_draw_pipeline(&DrawPipeline {
        vertex: &codes[0],
        fragment: &codes[1],
        color,
        blend: Blend::Over,
        constants: &[0, 0],
    })?;
    let target = gpu.create_target(ImageDesc {
        width: SIZE[0],
        height: SIZE[1],
        mips: 1,
        format: color,
    })?;
    let frame = gpu.create_buffer(size_of::<FrameData>() as u64, BufferKind::Upload)?;
    gpu.write(frame, 0, bytes_of(&FrameData::zeroed()))?;
    let readback = gpu.create_buffer(u64::from(SIZE[0] * SIZE[1] * 4), BufferKind::Readback)?;
    Ok(Table {
        gpu,
        sheet: Sheet::default(),
        plain,
        target,
        frame,
        readback,
    })
}

impl Table {
    fn draw(&mut self) -> Result<Vec<u8>> {
        let address = self.sheet.prepare(&mut self.gpu)?.expect("marks");
        let push = PushData {
            frame: self.gpu.address(self.frame)?,
            source: address as u32,
            target: (address >> 32) as u32,
            step_size: self.sheet.count() as u32,
            filter_shadow: SIZE[0] | SIZE[1] << 16,
        };
        let mut commands = self.gpu.begin_frame()?;
        self.sheet.upload(&mut commands)?;
        commands.draw(&Drawing {
            name: "sheet",
            pipeline: self.plain,
            color: self.target,
            size: SIZE,
            clear: false,
            push: bytes_of(&push),
            vertices: push.step_size * 6,
            instances: 1,
        });
        commands.copy_to_buffer(self.target, self.readback)?;
        commands.submit()?;
        self.gpu.read(self.readback, (SIZE[0] * SIZE[1] * 4) as usize)
    }

    fn picture(&mut self, paper: [u8; 4], fill: impl FnOnce(&mut Sheet)) -> Vec<u8> {
        self.sheet.clear();
        self.sheet.rect([0.0, 0.0, 640.0, 200.0], paper);
        fill(&mut self.sheet);
        self.draw().expect("picture")
    }
}

fn row(pixels: &[u8], y: usize) -> &[[u8; 4]] {
    let wide = SIZE[0] as usize * 4;
    pixels[y * wide..(y + 1) * wide].as_chunks().0
}

#[test]
fn thin_boxes_are_as_strong_as_they_are_wide() {
    let Some(mut table) = table() else { return };
    let bars = [
        (100.0, 0.0),
        (200.0, 0.25),
        (300.3, 0.25),
        (400.0, 1.0),
        (500.0, 2.5),
    ];
    let pixels = table.picture([0, 0, 0, 255], |sheet| {
        for (left, width) in bars {
            sheet.rect([left, 20.0, width, 100.0], [255; 4]);
        }
    });
    let line = row(&pixels, 60);
    for (left, width) in bars {
        let near = &line[left as usize - 5..left as usize + 8];
        let found: f32 = near.iter().map(|pixel| f32::from(pixel[0]) / 255.0).sum();
        assert!((found - width).abs() < 0.02, "{width} {found}");
    }
}

#[test]
fn a_clear_box_does_not_tint_its_border() {
    let Some(mut table) = table() else { return };
    let pixels = table.picture([0, 0, 0, 255], |sheet| {
        sheet.shape(&Shape {
            place: [100.5, 20.5, 200.0, 100.0],
            border: 3.0,
            color: [255, 255, 255, 0],
            edge: [255, 0, 0, 255],
            ..Shape::default()
        });
    });
    let line = row(&pixels, 60);
    let red: f32 = line.iter().map(|pixel| f32::from(pixel[0]) / 255.0).sum();
    assert!((red - 6.0).abs() < 0.05, "{red}");
    assert!(line.iter().all(|pixel| pixel[1] == 0 && pixel[2] == 0));
}

#[test]
fn text_and_paragraphs_match_a_canvas_and_keep_their_column() {
    let Some(mut table) = table() else { return };
    let Some(font) = thrust_platform::system_font() else {
        return;
    };
    table.sheet.add_font(&font).expect("font");
    table.sheet.add_font(ARABIC).expect("font");
    let ink = [240, 240, 230, 255];
    let mut canvas = Canvas::new(&font, SIZE).expect("canvas");
    canvas.clear(PAPER);
    let style = Style {
        size: 60.0,
        color: ink,
        ..Style::default()
    };
    canvas.text("o", [30.0, 120.0], 60.0, ink);
    let found = table.picture(PAPER, |sheet| {
        sheet.text("o", [30.0, 120.0], &style);
    });
    let pairs = found.as_chunks::<4>().0.iter().zip(canvas.pixels());
    let pairs = pairs.map(|(found, wanted)| (found[0], wanted.to_le_bytes()[0]));
    let letter = pairs.filter(|(_, wanted)| *wanted != PAPER[0]);
    let apart: Vec<f32> = letter
        .map(|(found, wanted)| f32::from(found.abs_diff(wanted)))
        .collect();
    let mean = apart.iter().sum::<f32>() / apart.len() as f32 / 2.55;
    let most = apart.iter().copied().fold(0.0, f32::max);
    assert!(apart.len() > 300 && mean < 1.0, "{mean} % {most}");
    println!("a letter is {mean:.2} % off a canvas, at most {most} of 255");

    let style = Style::default();
    let columns = [
        (WORDS, Align::Start),
        (WORDS, Align::Middle),
        (WORDS, Align::End),
        (SPEECH, Align::Start),
    ];
    let pixels = table.picture(PAPER, |sheet| {
        for (index, (text, align)) in columns.into_iter().enumerate() {
            sheet.paragraph(text, [10.0 + 160.0 * index as f32, 10.0, 130.0], align, &style);
        }
    });
    if let Some(folder) = std::env::var_os("THRUST_PICTURES") {
        let path = Path::new(&folder).join("paragraphs.png");
        thrust_asset::save_png(&path, SIZE, &pixels).expect("picture");
    }
    for y in 0..SIZE[1] as usize {
        for (x, pixel) in row(&pixels, y).iter().enumerate() {
            assert!(
                (8..142).contains(&(x % 160)) || pixel[..3] == PAPER[..3],
                "{x} {y}"
            );
        }
    }
}

#[test]
fn a_label_ends_with_an_ellipsis_inside_its_width() {
    let Some(font) = thrust_platform::system_font() else {
        return;
    };
    let mut sheet = Sheet::default();
    sheet.add_font(&font).unwrap();
    sheet.add_font(ARABIC).unwrap();
    let style = Style::default();
    for text in ["A name that is far too long", "السلام عليكم السلام عليكم"] {
        let whole = sheet.measure(text, f32::INFINITY, &style).x;
        assert_eq!(sheet.label(text, [0.0, 20.0, whole], Align::Start, &style), whole);
        let all = sheet.count();
        sheet.clear();
        let short = sheet.label(text, [0.0, 20.0, 80.0], Align::Start, &style);
        assert!(short > 60.0 && short <= 80.0 && sheet.count() < all, "{short}");
        sheet.clear();
        assert_eq!(sheet.label(text, [0.0, 20.0, 3.0], Align::Start, &style), 0.0);
        assert_eq!(sheet.count(), 0);
    }
}
