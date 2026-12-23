use crate::arguments::{Arguments, bad, file_in};
use crate::listing::rounded;
use crate::project::{Picture, Project};
use crate::session::Session;
use serde_json::{Value, json};
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;
use thrust_core::{Error, Result};

const DEFAULT_TOLERANCE: f64 = 0.01;
const VISIBLE_DIFFERENCE: u8 = 8;
const LARGEST_SIDE: u32 = 16_384;

pub(crate) struct Difference {
    pub mean: f64,
    pub changed: f64,
    pub area: Option<[f32; 4]>,
}

impl Picture {
    fn check(&self) -> Result<()> {
        let [width, height] = self.size;
        let fits = (1..=LARGEST_SIDE).contains(&width) && (1..=LARGEST_SIDE).contains(&height);
        if !fits || self.rgba.len() != width as usize * height as usize * 4 {
            return Err(Error::new(
                "agent.bad_picture",
                format_args!("{width}x{height} does not match {} bytes", self.rgba.len()),
            ));
        }
        Ok(())
    }

    fn crop(&self, region: [f32; 4]) -> Result<Self> {
        let [width, height] = self.size;
        let edge = |share: f32, size: u32| (share.clamp(0.0, 1.0) * size as f32).round() as u32;
        let [left, right] = [edge(region[0], width), edge(region[2], width)];
        let [top, bottom] = [edge(region[1], height), edge(region[3], height)];
        if left >= right || top >= bottom {
            return Err(bad(
                "region is empty, give [left, top, right, bottom] from 0 to 1",
            ));
        }
        let rows = (top..bottom).flat_map(|row| {
            let start = (row * width + left) as usize * 4;
            &self.rgba[start..start + (right - left) as usize * 4]
        });
        Ok(Self {
            size: [right - left, bottom - top],
            rgba: rows.copied().collect(),
        })
    }

    fn shrink(self, wanted: u32) -> Self {
        let factor = self.size[0].div_ceil(wanted.max(1)).min(self.size[1]);
        if factor <= 1 {
            return self;
        }
        let size = self.size.map(|side| side / factor);
        let mut rgba = Vec::with_capacity(size[0] as usize * size[1] as usize * 4);
        for y in 0..size[1] {
            for x in 0..size[0] {
                let mut sums = [0u32; 4];
                for row in y * factor..(y + 1) * factor {
                    let start = (row * self.size[0] + x * factor) as usize * 4;
                    for pixel in self.rgba[start..start + factor as usize * 4].as_chunks::<4>().0 {
                        sums.iter_mut()
                            .zip(pixel)
                            .for_each(|(sum, channel)| *sum += u32::from(*channel));
                    }
                }
                rgba.extend(sums.map(|sum| (sum / (factor * factor)) as u8));
            }
        }
        Self { size, rgba }
    }

    fn write(&self, path: &Path) -> Result<()> {
        let failed = || Error::wrap("agent.picture", path.display());
        let file = File::create(path).map_err(Error::wrap("agent.picture", path.display()))?;
        let mut encoder = png::Encoder::new(BufWriter::new(file), self.size[0], self.size[1]);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header().map_err(failed())?;
        writer.write_image_data(&self.rgba).map_err(failed())?;
        writer.finish().map_err(failed())
    }

    fn read(path: &Path) -> Result<Self> {
        let failed = || Error::wrap("agent.picture", path.display());
        let file = File::open(path).map_err(Error::wrap("agent.picture", path.display()))?;
        let mut decoder = png::Decoder::new(BufReader::new(file));
        decoder
            .set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
        let mut reader = decoder.read_info().map_err(failed())?;
        let bytes = reader
            .output_buffer_size()
            .ok_or_else(|| Error::new("agent.picture", "the picture is too large"))?;
        let mut pixels = vec![0; bytes];
        let info = reader.next_frame(&mut pixels).map_err(failed())?;
        pixels.truncate(info.buffer_size());
        let rgba = match info.color_type {
            png::ColorType::GrayscaleAlpha => pixels
                .as_chunks::<2>()
                .0
                .iter()
                .flat_map(|pixel| [pixel[0], pixel[0], pixel[0], pixel[1]])
                .collect(),
            _ => pixels,
        };
        let picture = Self {
            size: [info.width, info.height],
            rgba,
        };
        picture.check()?;
        Ok(picture)
    }

    pub(crate) fn difference(&self, other: &Self) -> Result<Difference> {
        if self.size != other.size {
            return Err(Error::new(
                "agent.other_size",
                format_args!("{:?} cannot be compared with {:?}", self.size, other.size),
            ));
        }
        let width = self.size[0] as usize;
        let (mut total, mut changed) = (0u64, 0u64);
        let (mut low, mut high) = ([usize::MAX; 2], [0; 2]);
        let pixels = self
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(other.rgba.as_chunks::<4>().0);
        for (index, (a, b)) in pixels.enumerate() {
            let gaps = [0, 1, 2].map(|channel| a[channel].abs_diff(b[channel]));
            total += gaps.iter().map(|gap| u64::from(*gap)).sum::<u64>();
            if gaps.iter().any(|gap| *gap > VISIBLE_DIFFERENCE) {
                changed += 1;
                let place = [index % width, index / width];
                low = [low[0].min(place[0]), low[1].min(place[1])];
                high = [high[0].max(place[0] + 1), high[1].max(place[1] + 1)];
            }
        }
        let count = (self.rgba.len() / 4) as f64;
        let share = |place: usize, axis: usize| place as f32 / self.size[axis] as f32;
        Ok(Difference {
            mean: total as f64 / (count * 3.0 * 255.0),
            changed: changed as f64 / count,
            area: (changed > 0).then(|| {
                [
                    share(low[0], 0),
                    share(low[1], 1),
                    share(high[0], 0),
                    share(high[1], 1),
                ]
            }),
        })
    }
}

impl<P: Project> Session<P> {
    pub(crate) fn picture(&mut self, project: &mut P, arguments: &Arguments<'_>) -> Result<Value> {
        let name = arguments.text("name")?.unwrap_or("picture");
        let file = file_in(&self.setup.folder, name, "png")?;
        let compare = arguments
            .text("compare")?
            .map(|path| Picture::read(Path::new(path)))
            .transpose()?;
        let mut picture = project.picture()?;
        picture.check()?;
        if let Some(region) = arguments.numbers("region")? {
            picture = picture.crop(region)?;
        }
        if let Some(width) = arguments.count("width")? {
            picture = picture.shrink(width.min(u64::from(LARGEST_SIDE)) as u32);
        }
        picture.write(&file)?;
        let mut answer = json!({
            "file": std::path::absolute(&file).unwrap_or(file).display().to_string(),
            "size": picture.size,
            "step": self.step,
        });
        if let (Some(other), Some(fields)) = (compare, answer.as_object_mut()) {
            let tolerance = arguments.number("tolerance")?.unwrap_or(DEFAULT_TOLERANCE);
            let difference = picture.difference(&other)?;
            fields.insert("same".into(), (difference.mean <= tolerance).into());
            fields.insert("mean_difference".into(), difference.mean.into());
            fields.insert("changed_pixels".into(), difference.changed.into());
            if let Some(area) = difference.area {
                fields.insert("changed_area".into(), area.map(rounded).to_vec().into());
            }
        }
        Ok(answer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient(size: [u32; 2]) -> Picture {
        let pixels = (0..size[0] * size[1]).flat_map(|index| [(index % 251) as u8, 40, 90, 255]);
        Picture {
            size,
            rgba: pixels.collect(),
        }
    }

    #[test]
    fn pictures_survive_a_file_and_differences_are_located() {
        let path = std::env::temp_dir().join(format!("thrust-agent-{}.png", std::process::id()));
        let picture = gradient([20, 10]);
        picture.write(&path).unwrap();
        let mut read = Picture::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(read.rgba, picture.rgba);
        assert_eq!(picture.difference(&read).unwrap().area, None);
        read.rgba[(3 * 20 + 5) * 4 + 1] = 200;
        let difference = picture.difference(&read).unwrap();
        assert_eq!(difference.area, Some([0.25, 0.3, 0.3, 0.4]));
        assert_eq!(difference.changed, 1.0 / 200.0);
        assert!(picture.difference(&gradient([10, 20])).is_err());
    }

    #[test]
    fn regions_and_smaller_copies() {
        let picture = gradient([20, 10]);
        let part = picture.crop([0.5, 0.0, 1.0, 0.5]).unwrap();
        assert_eq!((part.size, part.rgba[0]), ([10, 5], 10));
        assert!(picture.crop([0.5, 0.5, 0.5, 1.0]).is_err());
        let small = gradient([20, 10]).shrink(10);
        assert_eq!((small.size, small.rgba.len()), ([10, 5], 200));
        assert_eq!(gradient([20, 10]).shrink(100).size, [20, 10]);
    }
}
