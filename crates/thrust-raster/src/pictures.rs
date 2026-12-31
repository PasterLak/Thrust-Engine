use thrust_core::{Error, Result};
use thrust_ui::{Picture, PictureId};

pub(crate) const ART_SIDE: usize = 2048;
pub(crate) const FINE: u16 = 8;
pub(crate) const FLAG: u16 = 1 << 15;
const MOST_LEVELS: usize = 4;
const RIM: usize = 1;

#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Level {
    place: [u16; 4],
}

struct Art {
    levels: [Level; MOST_LEVELS],
    count: usize,
}

#[derive(Default)]
pub(crate) struct Pictures {
    arts: Vec<Art>,
    pen: [usize; 2],
    row: usize,
}

type Image = ([usize; 2], Vec<[u8; 4]>);

fn weighted(rgba: &[u8]) -> Vec<[u8; 4]> {
    let pixels = rgba.as_chunks::<4>().0.iter();
    let part = |channel: u8, alpha: u8| ((u16::from(channel) * u16::from(alpha) + 127) / 255) as u8;
    pixels
        .map(|[r, g, b, a]| [part(*r, *a), part(*g, *a), part(*b, *a), *a])
        .collect()
}

fn half(([width, height], pixels): &Image) -> Image {
    let size = [(width / 2).max(1), (height / 2).max(1)];
    let mut smaller = Vec::with_capacity(size[0] * size[1]);
    for y in 0..size[1] {
        for x in 0..size[0] {
            let mut sum = [2_u16; 4];
            for (down, across) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                let from = [(x * 2 + across).min(width - 1), (y * 2 + down).min(height - 1)];
                for (sum, part) in sum.iter_mut().zip(pixels[from[1] * width + from[0]]) {
                    *sum += u16::from(part);
                }
            }
            smaller.push(sum.map(|sum| (sum / 4) as u8));
        }
    }
    (size, smaller)
}

fn rimmed(([width, height], pixels): &Image) -> Image {
    let size = [width + RIM * 2, height + RIM * 2];
    let mut wider = Vec::with_capacity(size[0] * size[1]);
    for y in 0..size[1] {
        let row = y.saturating_sub(RIM).min(height - 1) * width;
        for x in 0..size[0] {
            wider.push(pixels[row + x.saturating_sub(RIM).min(width - 1)]);
        }
    }
    (size, wider)
}

impl Pictures {
    fn reserve(&mut self, [width, height]: [usize; 2]) -> Option<[usize; 2]> {
        let ([mut x, mut y], mut row) = (self.pen, self.row);
        if x + width > ART_SIDE {
            (x, y, row) = (0, y + row, 0);
        }
        if width > ART_SIDE || y + height > ART_SIDE {
            return None;
        }
        (self.pen, self.row) = ([x + width, y], row.max(height));
        Some([x, y])
    }

    pub fn is_empty(&self) -> bool {
        self.arts.is_empty()
    }

    pub fn add(
        &mut self,
        size: [u32; 2],
        rgba: &[u8],
        mut write: impl FnMut([usize; 4], &[u8]) -> Result<()>,
    ) -> Result<PictureId> {
        let size = size.map(|side| side as usize);
        if size.contains(&0) || rgba.len() != size[0] * size[1] * 4 {
            return Err(Error::new(
                "raster.picture",
                format!("{size:?} does not fit its pixels"),
            ));
        }
        let mut image = (size, weighted(rgba));
        let mut art = Art {
            levels: Default::default(),
            count: 0,
        };
        while art.count < MOST_LEVELS {
            let ([width, height], pixels) = rimmed(&image);
            let Some([x, y]) = self.reserve([width, height]) else {
                if art.count > 0 {
                    break;
                }
                return Err(Error::new("raster.picture", "no room for more pictures"));
            };
            write([x, y, width, height], pixels.as_flattened())?;
            let [wide, high] = image.0;
            art.levels[art.count].place = [x + RIM, y + RIM, wide, high].map(|side| side as u16 * FINE);
            art.count += 1;
            if wide.min(high) < 8 {
                break;
            }
            image = half(&image);
        }
        self.arts.push(art);
        Ok(PictureId(self.arts.len() as u32 - 1))
    }

    pub fn source(&self, picture: &Picture) -> Option<[u16; 4]> {
        let art = self.arts.get(picture.id.0 as usize)?;
        let [u, v, across, down] = picture.source.map(|part| part.clamp(0.0, 1.0));
        let wanted = picture.place[2].max(1.0) * f32::from(FINE);
        let levels = &art.levels[..art.count];
        let enough = levels
            .iter()
            .rposition(|level| f32::from(level.place[2]) * across >= wanted * 0.99);
        let level = levels[if picture.crisp { 0 } else { enough.unwrap_or(0) }];
        let [x, y, width, height] = level.place.map(f32::from);
        let start = [x + u * width, y + v * height].map(|side| side.round() as u16);
        let crisp = if picture.crisp { FLAG } else { 0 };
        let size = [across * width, down * height].map(|side| side.round() as u16);
        Some([start[0] | FLAG, start[1] | crisp, size[0], size[1]])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_gets_smaller_versions_and_the_fitting_one_is_used() {
        let mut pictures = Pictures::default();
        let mut written = Vec::new();
        let rgba = [200, 100, 50, 255].repeat(64 * 64);
        let id = pictures.add([64, 64], &rgba, |place, pixels| {
            assert_eq!(pixels.len(), place[2] * place[3] * 4);
            assert_eq!(pixels[..4], [200, 100, 50, 255]);
            written.push(place);
            Ok(())
        });
        let id = id.unwrap();
        assert_eq!(written.len(), 4);
        let width = |side: f32| {
            let picture = Picture::new(id, [0.0, 0.0, side, side]);
            pictures.source(&picture).unwrap()[2] / FINE
        };
        assert_eq!(
            [100.0, 64.0, 40.0, 32.0, 9.0, 3.0].map(width),
            [64, 64, 64, 32, 16, 8]
        );
        assert!(pictures.source(&Picture::new(PictureId(9), [0.0; 4])).is_none());
    }

    #[test]
    fn a_full_store_says_so() {
        let mut pictures = Pictures::default();
        let rgba = vec![0; 1500 * 1500 * 4];
        let mut add = || pictures.add([1500, 1500], &rgba, |_, _| Ok(()));
        assert!(add().is_ok() && add().is_err());
        assert!(pictures.add([4, 4], &[0; 3], |_, _| Ok(())).is_err());
    }
}
