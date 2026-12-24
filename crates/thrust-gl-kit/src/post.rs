use crate::context::{Blend, Gl, Raster};
use crate::program::Program;
use crate::target::{Format, Target};
use thrust_core::Result;

const LEVELS: usize = 5;
const SHAFT_SOURCE: usize = 1;
const SCREEN: &str = include_str!("../shaders/screen.glsl");

#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub exposure: f32,
    pub bloom: f32,
    pub threshold: f32,
    pub sun: [f32; 2],
    pub shafts: f32,
    pub shaft_color: [f32; 3],
    pub tint: [f32; 3],
    pub contrast: f32,
    pub vignette: f32,
    pub aberration: f32,
    pub fade: f32,
    pub time: f32,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            exposure: 1.0,
            bloom: 0.35,
            threshold: 1.0,
            sun: [0.5; 2],
            shafts: 0.0,
            shaft_color: [1.0; 3],
            tint: [1.0; 3],
            contrast: 1.0,
            vignette: 0.3,
            aberration: 0.0,
            fade: 1.0,
            time: 0.0,
        }
    }
}

struct Targets {
    source: [u32; 2],
    levels: [Target; LEVELS],
    shafts: Target,
    picture: Target,
}

pub struct Post {
    shrink: Program,
    grow: Program,
    shafts: Program,
    develop: Program,
    finish: Program,
    targets: Option<Targets>,
}

fn texel(size: [u32; 2]) -> [f32; 2] {
    size.map(|side| 1.0 / side as f32)
}

impl Targets {
    fn new(gl: &Gl, source: [u32; 2]) -> Result<Self> {
        let level = |index: usize| {
            let size = source.map(|side| (side >> (index + 1)).max(1));
            Target::new(gl, size, Format::Hdr, false)
        };
        Ok(Self {
            source,
            levels: [level(0)?, level(1)?, level(2)?, level(3)?, level(4)?],
            shafts: level(SHAFT_SOURCE)?,
            picture: Target::new(gl, source, Format::Rgba8, false)?,
        })
    }

    fn release(self, gl: &Gl) {
        for level in self.levels {
            level.release(gl);
        }
        self.shafts.release(gl);
        self.picture.release(gl);
    }
}

impl Post {
    pub fn new(gl: &Gl) -> Result<Self> {
        let load = |name: &str, fragment: &str, samplers: &[&str]| {
            Program::new(gl, name, &[SCREEN], &[fragment], &[], samplers)
        };
        Ok(Self {
            shrink: load("shrink", include_str!("../shaders/shrink.glsl"), &["source"])?,
            grow: load("grow", include_str!("../shaders/grow.glsl"), &["source"])?,
            shafts: load("shafts", include_str!("../shaders/shafts.glsl"), &["source"])?,
            finish: load("finish", include_str!("../shaders/finish.glsl"), &["picture"])?,
            develop: load(
                "develop",
                include_str!("../shaders/develop.glsl"),
                &["scene", "bloom", "shafts"],
            )?,
            targets: None,
        })
    }

    pub fn run(&mut self, gl: &Gl, scene: &Target, look: &Look) -> Result<()> {
        if self
            .targets
            .as_ref()
            .is_none_or(|targets| targets.source != scene.size())
        {
            if let Some(old) = self.targets.take() {
                old.release(gl);
            }
            self.targets = Some(Targets::new(gl, scene.size())?);
        }
        let Some(targets) = &self.targets else {
            return Ok(());
        };
        let mut source = scene;
        for (index, level) in targets.levels.iter().enumerate() {
            let [x, y] = texel(source.size());
            let threshold = if index == 0 { look.threshold } else { 0.0 };
            gl.begin(Some(level), None);
            self.shrink.bind(gl, Raster::SCREEN, &[source.color()]);
            self.shrink.params(gl, &[[x, y, threshold, 0.0]]);
            gl.draw_screen();
            source = level;
        }
        if look.shafts > 0.0 {
            gl.begin(Some(&targets.shafts), None);
            self.shafts
                .bind(gl, Raster::SCREEN, &[targets.levels[SHAFT_SOURCE].color()]);
            let [size_x, size_y] = targets.shafts.size();
            let aspect = size_x as f32 / size_y as f32;
            self.shafts
                .params(gl, &[[look.sun[0], look.sun[1], aspect, look.time]]);
            gl.draw_screen();
        }
        let add = Raster {
            blend: Blend::Add,
            ..Raster::SCREEN
        };
        for index in (0..LEVELS - 1).rev() {
            let smaller = &targets.levels[index + 1];
            let [x, y] = texel(smaller.size());
            gl.begin(Some(&targets.levels[index]), None);
            self.grow.bind(gl, add, &[smaller.color()]);
            self.grow.params(gl, &[[x, y, 0.85, 0.0]]);
            gl.draw_screen();
        }
        gl.begin(Some(&targets.picture), None);
        self.develop.bind(
            gl,
            Raster::SCREEN,
            &[scene.color(), targets.levels[0].color(), targets.shafts.color()],
        );
        let [x, y] = texel(scene.size());
        let [red, green, blue] = look.tint;
        let [shaft_red, shaft_green, shaft_blue] = look.shaft_color;
        self.develop.params(
            gl,
            &[
                [x, y, look.exposure, look.bloom],
                [red, green, blue, look.contrast],
                [look.vignette, look.aberration, look.fade, look.time],
                [shaft_red, shaft_green, shaft_blue, look.shafts],
            ],
        );
        gl.draw_screen();
        gl.begin(None, None);
        self.finish.bind(gl, Raster::SCREEN, &[targets.picture.color()]);
        self.finish.params(gl, &[[x, y, look.time.fract(), 0.0]]);
        gl.draw_screen();
        Ok(())
    }
}
