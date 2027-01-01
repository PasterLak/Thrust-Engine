use crate::device::{Attribute, Buffer, Device, Format, Program, Unit};
use crate::programs::paint_source;
use crate::texture::Texture;
use std::mem::size_of;
use thrust_core::Result;
use thrust_core::bytemuck::cast_slice;
use thrust_platform::GlContext;
use thrust_raster::backend::{BufferKind, BufferUse, Filter, Pixels, TextureLayout};
use thrust_raster::{Canvas, Quad};

const COPIES: usize = 3;
const CORNERS: [u16; 6] = [0, 1, 2, 2, 1, 3];

pub struct GlCanvas {
    device: Device,
    program: Program,
    corners: Buffer,
    buffers: Vec<Buffer>,
    next: usize,
    letters: Texture,
    pictures: Option<Texture>,
    texel: f32,
}

impl GlCanvas {
    pub(crate) fn on(device: Device, letters: usize, quads: usize) -> Result<Self> {
        let source = paint_source(device.can.embedded);
        let program = device.program(&source.name, source.vertex, source.fragment)?;
        device.take_over();
        let corners = device.buffer(BufferKind::Indices, size_of_val(&CORNERS), BufferUse::Fixed)?;
        device.write_buffer(&corners, 0, cast_slice(&CORNERS))?;
        let bytes = quads * size_of::<Quad>();
        let buffers = (0..COPIES)
            .map(|_| device.buffer(BufferKind::Vertices, bytes, BufferUse::PerFrame))
            .collect::<Result<_>>()?;
        let blank = vec![0; letters * letters];
        let size = [letters as u32; 2];
        let layout = TextureLayout::plain(Pixels::Coverage, size, Filter::Exact, Some(&blank));
        Ok(Self {
            letters: device.texture(layout)?,
            pictures: None,
            texel: 1.0 / letters as f32,
            device,
            program,
            corners,
            buffers,
            next: 0,
        })
    }

    pub(crate) fn draw(&mut self, size: [u32; 2], quads: &[Quad]) -> Result<()> {
        let device = &self.device;
        device.take_over();
        let buffer = &self.buffers[self.next];
        self.next = (self.next + 1) % COPIES;
        device.write_buffer(buffer, 0, cast_slice(quads))?;
        device.depth_state(false, false, None);
        device.blend(true);
        device.use_program(&self.program);
        let [width, height] = size.map(|side| 1.0 / side.max(1) as f32);
        device.set_texel(&self.program, [width, height, self.texel]);
        device.bind_texture(Unit::Source, &self.letters);
        if let Some(pictures) = &self.pictures {
            device.bind_texture(Unit::Art, pictures);
        }
        for (slot, format, offset) in [
            (0, Format::Float, 0),
            (1, Format::Unit16, 16),
            (2, Format::Unit16, 24),
        ] {
            let attribute = Attribute {
                slot,
                count: 4,
                format,
                stride: size_of::<Quad>() as i32,
                offset,
                per_instance: true,
            };
            device.attribute(buffer, &attribute);
        }
        device.bind_indices(&self.corners);
        device.draw_indexed(CORNERS.len() as u32, 0, false, quads.len() as u32);
        Ok(())
    }
}

impl Canvas for GlCanvas {
    type Context = GlContext;

    fn new(context: GlContext, letters: usize, quads: usize) -> Result<Self> {
        Self::on(Device::new(context)?, letters, quads)
    }

    fn write_letters(&self, place: [usize; 4], pixels: &[u8]) -> Result<()> {
        self.device.write_texture(&self.letters, 0, place, pixels)
    }

    fn open_pictures(&mut self, side: usize) -> Result<()> {
        self.device.make_current()?;
        let blank = vec![0; side * side * 4];
        let layout = TextureLayout::plain(Pixels::Rgba8, [side as u32; 2], Filter::Smooth, Some(&blank));
        self.pictures = Some(self.device.texture(layout)?);
        Ok(())
    }

    fn write_picture(&self, place: [usize; 4], pixels: &[u8]) -> Result<()> {
        self.device.make_current()?;
        match &self.pictures {
            Some(texture) => self.device.write_texture(texture, 0, place, pixels),
            None => Ok(()),
        }
    }

    fn present(&mut self, size: [u32; 2], quads: &[Quad]) -> Result<()> {
        self.device.make_current()?;
        self.device.begin(None, size, true, false);
        self.draw(size, quads)?;
        self.device.present(size)
    }

    fn picture(&mut self, size: [u32; 2], quads: &[Quad]) -> Result<Vec<u8>> {
        self.device.make_current()?;
        let layout = TextureLayout::plain(Pixels::Rgba8, size, Filter::Smooth, None);
        let color = self.device.texture(layout)?;
        let target = self.device.picture_target(size, Some(&color), false, 1)?;
        self.device.begin(Some(&target), size, true, false);
        self.draw(size, quads)?;
        let pixels = self.device.read_picture(&target, size);
        self.device.delete_target(target);
        self.device.delete_texture(color);
        self.device.check("picture")?;
        Ok(pixels)
    }

    fn describe(&self) -> String {
        self.device.describe()
    }

    fn problems(&self) -> u32 {
        self.device.problems()
    }
}

#[cfg(test)]
mod tests {
    use crate::Painter;
    use thrust_platform::{GlConfig, GlContext, GlFlavor, system_font};
    use thrust_raster::Align;

    fn painter(capacity: usize) -> Option<Painter> {
        let config = GlConfig {
            flavor: GlFlavor::Desktop,
            debug: true,
            vertical_sync: false,
        };
        let (Ok(context), Some(font)) = (GlContext::offscreen(config), system_font()) else {
            println!("skipped, no OpenGL or no font");
            return None;
        };
        match Painter::new(context, font, capacity) {
            Err(error) if error.code == "gl.limit" => {
                println!("skipped, {error}");
                None
            }
            made => Some(made.expect("painter")),
        }
    }

    #[test]
    fn rectangles_cover_their_pixels_in_order() {
        let Some(mut painter) = painter(8) else { return };
        painter.begin();
        painter.rect([0.0, 0.0, 16.0, 8.0], [10, 20, 30, 255]);
        painter.rect([2.0, 1.0, 3.0, 2.0], [200, 100, 50, 255]);
        let pixels = painter.picture([16, 8]).expect("picture");
        for y in 0..8 {
            for x in 0..16 {
                let inside = (2..5).contains(&x) && (1..3).contains(&y);
                let wanted = if inside { [200, 100, 50] } else { [10, 20, 30] };
                let start = (y * 16 + x) * 4;
                assert_eq!(pixels[start..start + 3], wanted, "{x} {y}");
            }
        }
        assert_eq!(painter.problems(), 0);
    }

    #[test]
    fn long_lines_end_with_an_ellipsis_inside_the_limit() {
        let Some(mut painter) = painter(64) else { return };
        painter.begin();
        let text = "Документы and more";
        let whole = painter.width(text, 16).expect("width");
        assert_eq!(
            painter.text(text, [0.0; 2], 16, [255; 4], whole).expect("text"),
            whole
        );
        painter.begin();
        let short = painter.text(text, [0.0; 2], 16, [255; 4], 60.0).expect("text");
        assert!(short > 40.0 && short <= 60.0, "{short}");
        let pixels = painter.picture([128, 24]).expect("picture");
        let lit =
            |from: usize, to: usize| (0..24).any(|y| (from..to).any(|x| pixels[(y * 128 + x) * 4] > 100));
        assert!(lit(0, 60) && !lit(62, 128));
        assert_eq!(painter.problems(), 0);
    }

    #[test]
    fn joined_scripts_keep_the_limit_and_use_a_second_font() {
        const ARABIC: &[u8] = include_bytes!("../../thrust-text/tests/fonts/arabic.ttf");
        const DEVANAGARI: &[u8] = include_bytes!("../../thrust-text/tests/fonts/devanagari.ttf");
        let Some(mut painter) = painter(64) else { return };
        painter.add_font(ARABIC.to_vec()).expect("font");
        painter.add_font(DEVANAGARI.to_vec()).expect("font");
        for text in ["السلام عليكم", "नमस्ते नमस्ते"] {
            painter.begin();
            let twice = painter.width(text, 32).expect("width");
            assert!((twice / painter.width(text, 16).expect("width") - 2.0).abs() < 0.01);
            let whole = painter.width(text, 16).expect("width");
            let drawn = painter.text(text, [0.0; 2], 16, [255; 4], whole).expect("text");
            assert!(whole > 40.0 && drawn == whole, "{whole} {drawn}");
            painter.begin();
            let short = painter.text(text, [0.0; 2], 16, [255; 4], 40.0).expect("text");
            assert!(short > 20.0 && short <= 40.0, "{short}");
            let pixels = painter.picture([128, 24]).expect("picture");
            let lit =
                |from: usize, to: usize| (0..24).any(|y| (from..to).any(|x| pixels[(y * 128 + x) * 4] > 100));
            assert!(lit(0, 40) && !lit(43, 128), "{text}");
        }
        assert_eq!(painter.problems(), 0);
    }

    #[test]
    fn paragraphs_keep_their_column_on_their_side() {
        const ARABIC: &[u8] = include_bytes!("../../thrust-text/tests/fonts/arabic.ttf");
        let Some(mut painter) = painter(256) else { return };
        painter.add_font(ARABIC.to_vec()).expect("font");
        let latin = "Several words that need more than one line";
        let arabic = "السلام عليكم السلام عليكم السلام عليكم";
        for (text, align, side) in [
            (latin, Align::Start, 0),
            (latin, Align::End, 1),
            (arabic, Align::Start, 1),
        ] {
            painter.begin();
            let place = [20.0, 4.0, 100.0];
            let height = painter.paragraph(text, place, align, 16, [255; 4]).expect("text");
            assert_eq!(height, painter.measure(text, 100.0, 16).expect("size"));
            assert!(height >= painter.line_height(16) * 2.0);
            let pixels = painter.picture([140, 100]).expect("picture");
            let lit = |x: &usize| (0..100).any(|y| pixels[(y * 140 + x) * 4] > 60);
            let (first, last) = ((0..140).find(lit).unwrap(), (0..140).rfind(lit).unwrap());
            assert!(first >= 18 && last <= 121, "{first} {last}");
            assert!(
                [first.abs_diff(20), last.abs_diff(119)][side] < 4,
                "{first} {last}"
            );
        }
        assert_eq!((painter.lost(), painter.problems()), (0, 0));
    }

    #[test]
    fn pictures_keep_their_colors_at_any_size() {
        use thrust_ui::{Pen, Picture};
        let Some(mut painter) = painter(16) else { return };
        let mut rgba = [255, 0, 0, 255].repeat(32 * 32);
        for row in rgba.as_chunks_mut::<{ 32 * 4 }>().0 {
            row[16 * 4..].copy_from_slice(&[0, 0, 255, 0].repeat(16));
        }
        let id = painter.add_picture([32, 32], &rgba).expect("picture");
        for (side, crisp) in [(32.0, false), (8.0, false), (100.0, false), (100.0, true)] {
            painter.begin();
            painter.rect([0.0, 0.0, 128.0, 128.0], [0, 200, 0, 255]);
            let picture = Picture {
                crisp,
                ..Picture::new(id, [4.0, 4.0, side, side])
            };
            Pen::clip(&mut painter, Some([4.0, 4.0, side, side * 0.5]));
            Pen::picture(&mut painter, &picture);
            let pixels = painter.picture([128, 128]).expect("picture");
            let at = |x: f32, y: f32| {
                let start = ((4.0 + side * y) as usize * 128 + (4.0 + side * x) as usize) * 4;
                [pixels[start], pixels[start + 1], pixels[start + 2]]
            };
            assert_eq!(
                [at(0.2, 0.2), at(0.8, 0.2), at(0.2, 0.8)],
                [[255, 0, 0], [0, 200, 0], [0, 200, 0]]
            );
            let edge = at(0.49, 0.2);
            assert!(edge[2] == 0, "{edge:?}");
        }
        assert_eq!((painter.lost(), painter.problems()), (0, 0));
    }

    #[test]
    fn an_interface_lies_over_the_scene_and_leaves_the_rest() {
        use crate::{Environment, Quality, Renderer, RendererConfig, SceneDesc, SceneHost, Studio, View};
        use thrust_core::math::Vec3;
        let config = GlConfig {
            flavor: GlFlavor::Desktop,
            debug: true,
            vertical_sync: false,
        };
        let (Ok(context), Some(font)) = (GlContext::offscreen(config), system_font()) else {
            println!("skipped, no OpenGL or no font");
            return;
        };
        let config = RendererConfig {
            output: [64, 32],
            quality: Quality {
                studio: true,
                ..Quality::phone()
            },
            coding: None,
        };
        let mut renderer = match Renderer::new(context, &config) {
            Ok(renderer) => renderer,
            Err(error) if error.code == "gl.limit" => {
                println!("skipped, {error}");
                return;
            }
            Err(error) => panic!("{error}"),
        };
        let folder = std::env::temp_dir();
        let store = std::sync::Arc::new(thrust_asset::AssetStore::folder(&folder, &folder));
        renderer.load_scene(&SceneDesc::default(), &store).expect("scene");
        renderer.set_studio(Studio {
            sky: Vec3::splat(0.5),
            ..Studio::default()
        });
        let mut painter = renderer.painter(font, 64).expect("painter");
        let view = View {
            eye: Vec3::Y,
            forward: Vec3::NEG_Z,
            time: 0.0,
            debug: 0,
            vertical_fov: 0.9,
            delta: 1.0 / 60.0,
            reset: true,
        };
        let mut draw = |painted: bool| {
            renderer.render(&view, &Environment::default()).expect("render");
            painter.begin();
            if painted {
                painter.rect([8.0, 4.0, 16.0, 8.0], [200, 100, 50, 255]);
                painter.text("A", [40.0, 4.0], 20, [255; 4], 20.0).expect("text");
            }
            renderer.paint(&mut painter).expect("paint");
            renderer.read_picture().expect("picture")
        };
        let [bare, first, second, after] = [false, true, true, false].map(&mut draw);
        let at = |x: usize, y: usize| (y * 64 + x) * 4;
        assert_eq!((&first, &bare), (&second, &after));
        assert_eq!(first[at(10, 6)..at(10, 6) + 3], [200, 100, 50]);
        assert_eq!(first[at(2, 25)..at(2, 25) + 3], bare[at(2, 25)..at(2, 25) + 3]);
        assert!((36..64).any(|x| first[at(x, 12)] != bare[at(x, 12)]));
        assert_eq!(renderer.problems().expect("problems"), 0);
    }

    #[test]
    fn what_does_not_fit_is_counted() {
        let Some(mut painter) = painter(2) else { return };
        painter.begin();
        for _ in 0..5 {
            painter.rect([0.0, 0.0, 1.0, 1.0], [255; 4]);
        }
        assert_eq!(painter.lost(), 3);
    }
}
