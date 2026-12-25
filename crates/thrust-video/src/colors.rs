use crate::decoder::Planes;

const SHIFT: i32 = 14;
const HALF: i32 = 1 << (SHIFT - 1);

#[derive(Clone, Copy)]
struct Mix {
    luma: i32,
    dark: i32,
    red: i32,
    green: [i32; 2],
    blue: i32,
}

impl Mix {
    fn new([red, blue]: [f64; 2], full: bool) -> Self {
        let green = 1.0 - red - blue;
        let (luma, chroma) = if full {
            (1.0, 1.0)
        } else {
            (255.0 / 219.0, 255.0 / 224.0)
        };
        let whole = |value: f64| (value * f64::from(1 << SHIFT)).round() as i32;
        Self {
            luma: whole(luma),
            dark: if full { 0 } else { 16 },
            red: whole(2.0 * (1.0 - red) * chroma),
            green: [
                whole(2.0 * (1.0 - blue) * blue / green * chroma),
                whole(2.0 * (1.0 - red) * red / green * chroma),
            ],
            blue: whole(2.0 * (1.0 - blue) * chroma),
        }
    }

    fn pixel(&self, luma: u8, blue: i32, red: i32) -> u32 {
        let light = (i32::from(luma) - self.dark) * self.luma + HALF;
        let part = |value: i32| (value >> SHIFT).clamp(0, 255) as u32;
        part(light + red * self.red)
            | part(light - blue * self.green[0] - red * self.green[1]) << 8
            | part(light + blue * self.blue) << 16
            | 255 << 24
    }
}

pub(crate) fn paint(planes: &Planes<'_>, pixels: &mut [u32]) {
    let shares = if planes.wide {
        [0.2126, 0.0722]
    } else {
        [0.299, 0.114]
    };
    let mix = Mix::new(shares, planes.full);
    let [width, _] = planes.size;
    let (luma, stride) = planes.luma;
    for (row, target) in pixels.chunks_exact_mut(width).enumerate() {
        let own = &luma[row * stride..][..width];
        match &planes.chroma {
            Some(([blue, red], stride)) => {
                let from = row / 2 * stride;
                let [blue, red] = [blue, red].map(|plane| &plane[from..from + width.div_ceil(2)]);
                let pairs = target.chunks_mut(2).zip(own.chunks(2)).zip(blue.iter().zip(red));
                for ((target, own), (blue, red)) in pairs {
                    let [blue, red] = [blue, red].map(|part| i32::from(*part) - 128);
                    for (target, luma) in target.iter_mut().zip(own) {
                        *target = mix.pixel(*luma, blue, red);
                    }
                }
            }
            None => {
                for (target, luma) in target.iter_mut().zip(own) {
                    *target = mix.pixel(*luma, 0, 0);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn black_white_and_red_come_out_right() {
        let mix = Mix::new([0.2126, 0.0722], false);
        assert_eq!(mix.pixel(16, 0, 0), 0xff00_0000);
        assert_eq!(mix.pixel(235, 0, 0), 0xffff_ffff);
        let red = mix.pixel(63, 102 - 128, 240 - 128);
        assert!(red & 255 > 252 && red >> 8 & 0xffff < 0x0303, "{red:x}");
        assert_eq!(Mix::new([0.299, 0.114], true).pixel(128, 0, 0), 0xff80_8080);
    }
}
