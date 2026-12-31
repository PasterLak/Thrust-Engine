mod support;

use support::{Stage, Timing, ball, colored, difference, floor, place, single};
use thrust_asset::Mesh;
use thrust_core::math::{Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_render::{EffectStage, SceneDesc, ScreenEffect};

const SETTLE: u32 = 60;
const MOST_NOISE: f32 = 0.6;
const SAME: &str = "vec3 paint(Pixel pixel) {\n    return pixel.color;\n}";
const TURNED: &str = "vec3 paint(Pixel pixel) {\n    return 1.0 - pixel.color;\n}";
const BROKEN: &str = "vec3 paint(Pixel pixel) {\n    return pixel.colour;\n}";
const PULSE: &str = "vec3 paint(Pixel pixel) {
    float reach = length(pixel.place - effect.values[0].xyz);
    float ring = ramp(0.7, 0.0, abs(reach - effect.values[0].w));
    vec2 grid = abs(fract(pixel.place.xz) - 0.5);
    float lines = ramp(0.46, 0.5, max(grid.x, grid.y));
    return pixel.color + effect.values[1].rgb * ring * (0.35 + lines);
}";
const INK: &str = "vec3 paint(Pixel pixel) {
    vec2 step = 1.4 / pixel.size;
    vec2 ways[4] = { vec2(step.x, 0.0), vec2(-step.x, 0.0), vec2(0.0, step.y), vec2(0.0, -step.y) };
    float bend = 0.0;
    float gap = 0.0;
    float around = 0.0;
    for (int index = 0; index < 4; ++index) {
        vec2 uv = pixel.uv + ways[index];
        bend = max(bend, 1.0 - dot(facing(uv), facing(pixel.uv)));
        around += away(uv);
    }
    gap = abs(around - 4.0 * pixel.away) / pixel.away;
    float line = max(ramp(0.15, 0.5, bend), ramp(0.02, 0.06, gap));
    float steps = effect.values[0].x;
    float level = max(dot(pixel.color, vec3(0.3, 0.59, 0.11)), 0.01);
    vec3 flat = pixel.color * (floor(level * steps + 0.5) / steps / level);
    return mix(flat, vec3(0.05, 0.04, 0.08), line);
}";

fn scene() -> SceneDesc {
    let colors = [
        [0.42, 0.4, 0.37],
        [0.75, 0.16, 0.1],
        [0.1, 0.35, 0.7],
        [0.8, 0.6, 0.15],
    ];
    let shapes = [ball(48, 0.0), Mesh::cuboid(vec3(0.8, 1.3, 0.8)), ball(48, 5.0)];
    let mut meshes = vec![floor(0, 60.0)];
    let mut instances = vec![place(0, Vec3::ZERO)];
    for (index, mesh) in shapes.into_iter().enumerate() {
        meshes.push(single(index + 1, mesh));
        let height = if index == 1 { 1.3 } else { 1.0 };
        instances.push(place(index + 1, vec3(index as f32 * 3.0 - 3.0, height, 0.0)));
    }
    SceneDesc {
        materials: colors.into_iter().map(|color| colored(color, 0.5)).collect(),
        meshes,
        instances,
        ..SceneDesc::default()
    }
}

struct Trial {
    stage: Stage,
    everywhere: Vec<bool>,
}

impl Trial {
    fn show(&mut self, name: &str) -> Result<Vec<u8>> {
        self.stage.rewind();
        (0..SETTLE).try_for_each(|_| self.stage.draw(None))?;
        let picture = self.stage.picture(name)?;
        let mut timing = Timing::default();
        (0..120).try_for_each(|_| self.stage.draw(Some(&mut timing)))?;
        println!("{name}");
        timing.report(&["post", "effects"]);
        Ok(picture)
    }

    fn expect(&self, what: &str, a: &[u8], b: &[u8]) -> Result<()> {
        let apart = difference(a, b, &self.everywhere);
        println!("{what}: {apart:.3} of 255 apart");
        if apart > MOST_NOISE {
            return Err(Error::new("effects.picture", format!("{what} went wrong")));
        }
        Ok(())
    }

    fn add(&mut self, name: &'static str, stage: EffectStage, source: &'static str) -> Result<usize> {
        let effect = ScreenEffect::new(name, stage, source);
        self.stage.add_effect(&effect)
    }

    fn set(&mut self, effects: &[usize], values: Option<[f32; 8]>) -> Result<()> {
        let mut all = effects.iter();
        all.try_for_each(|effect| self.stage.renderer.set_effect(*effect, values))
    }
}

fn main() -> Result<()> {
    let mut stage = Stage::new("screen-effects")?;
    (stage.eye, stage.target) = (vec3(0.0, 3.2, 8.5), vec3(0.0, 0.9, 0.0));
    stage.load(&scene())?;
    let plain = Vec::new();
    let mut trial = Trial {
        stage,
        everywhere: plain,
    };
    let plain = trial.show("plain")?;
    trial.everywhere = vec![true; plain.len() / 4];
    let light = trial.add("same light", EffectStage::Light, SAME)?;
    let again = trial.add("same light again", EffectStage::Light, SAME)?;
    let kept = trial.add("same picture", EffectStage::Picture, SAME)?;
    let turned = trial.add("turned", EffectStage::Picture, TURNED)?;
    let pulse = trial.add("pulse", EffectStage::Light, PULSE)?;
    let ink = trial.add("ink", EffectStage::Picture, INK)?;
    let Err(error) = trial.add("broken", EffectStage::Picture, BROKEN) else {
        return Err(Error::new("effects.broken", "a broken effect was accepted"));
    };
    let text = error.to_string();
    println!(
        "{}",
        text.lines().find(|line| line.contains("colour")).unwrap_or(&text)
    );

    let on = Some([0.0; 8]);
    for effects in [&[light][..], &[kept], &[light, kept], &[light, again, kept]] {
        trial.set(effects, on)?;
        let picture = trial.show("same")?;
        trial.expect(
            &format!("{} effects that change nothing", effects.len()),
            &plain,
            &picture,
        )?;
        trial.set(effects, None)?;
    }
    trial.set(&[light, kept, turned], on)?;
    let mut picture = trial.show("turned")?;
    for pixel in picture.as_chunks_mut::<4>().0 {
        pixel[..3].iter_mut().for_each(|value| *value = 255 - *value);
    }
    trial.expect("a turned picture, turned back", &plain, &picture)?;
    trial.set(&[light, kept, turned], None)?;

    trial.set(&[pulse], Some([0.0, 0.0, 0.0, 4.2, 0.2, 1.6, 2.4, 0.0]))?;
    trial.show("pulse")?;
    trial.set(&[pulse], None)?;
    trial.set(&[ink], Some([5.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]))?;
    trial.show("ink")?;
    trial.stage.finish()
}
