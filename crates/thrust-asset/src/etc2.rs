use crate::TextureKind;

const SHADES: [[i32; 2]; 8] = [
    [2, 8],
    [5, 17],
    [9, 29],
    [13, 42],
    [18, 60],
    [24, 80],
    [33, 106],
    [47, 183],
];

const STEPS: [[i32; 8]; 16] = [
    [-3, -6, -9, -15, 2, 5, 8, 14],
    [-3, -7, -10, -13, 2, 6, 9, 12],
    [-2, -5, -8, -13, 1, 4, 7, 12],
    [-2, -4, -6, -13, 1, 3, 5, 12],
    [-3, -6, -8, -12, 2, 5, 7, 11],
    [-3, -7, -9, -11, 2, 6, 8, 10],
    [-4, -7, -8, -11, 3, 6, 7, 10],
    [-3, -5, -8, -11, 2, 4, 7, 10],
    [-2, -6, -8, -10, 1, 5, 7, 9],
    [-2, -5, -8, -10, 1, 4, 7, 9],
    [-2, -4, -8, -10, 1, 3, 7, 9],
    [-2, -5, -7, -10, 1, 4, 6, 9],
    [-3, -4, -7, -10, 2, 3, 6, 9],
    [-1, -2, -3, -10, 0, 1, 2, 9],
    [-4, -6, -8, -9, 3, 5, 7, 8],
    [-3, -5, -7, -9, 2, 4, 6, 8],
];

type Block = [[i32; 4]; 16];

struct Half {
    table: usize,
    picks: u32,
    error: i32,
}

pub(crate) fn encode(rgba: &[u8], [width, height]: [usize; 2], kind: TextureKind, output: &mut Vec<u8>) {
    for top in (0..height).step_by(4) {
        for left in (0..width).step_by(4) {
            let block: Block = std::array::from_fn(|index| {
                let x = (left + index / 4).min(width - 1);
                let y = (top + index % 4).min(height - 1);
                let texel = (y * width + x) * 4;
                std::array::from_fn(|channel| i32::from(rgba[texel + channel]))
            });
            let channel = |index: usize| single(&block.map(|texel| texel[index]));
            match kind {
                TextureKind::Color | TextureKind::Data => output.extend(color(&block)),
                TextureKind::ColorCutout => {
                    output.extend(channel(3));
                    output.extend(color(&block));
                }
                TextureKind::Normal => {
                    output.extend(channel(0));
                    output.extend(channel(1));
                }
                TextureKind::Height => output.extend(channel(0)),
            }
        }
    }
}

fn side(index: usize, flipped: bool) -> usize {
    if flipped { index % 4 / 2 } else { index / 8 }
}

fn mean(block: &Block, flipped: bool, half: usize) -> [i32; 3] {
    std::array::from_fn(|channel| {
        let texels = block
            .iter()
            .enumerate()
            .filter(|(index, _)| side(*index, flipped) == half);
        texels.map(|(_, texel)| texel[channel]).sum::<i32>()
    })
}

fn color(block: &Block) -> [u8; 8] {
    let mut best = (i32::MAX, 0);
    for flipped in [false, true] {
        let sums = [0, 1].map(|half| mean(block, flipped, half));
        let fine = sums.map(|sum| sum.map(|value| (value * 31 + 1020) / 2040));
        let near = (0..3).all(|channel| (-4..4).contains(&(fine[1][channel] - fine[0][channel])));
        let (head, bases) = if near {
            let mut head = 1u64 << 33;
            for (channel, (first, second)) in fine[0].iter().zip(&fine[1]).enumerate() {
                let shift = 56 - channel as u32 * 8;
                let step = second - first;
                head |= ((*first as u64) << 3 | (step & 7) as u64) << shift;
            }
            (head, fine.map(|base| base.map(|value| value << 3 | value >> 2)))
        } else {
            let coarse = sums.map(|sum| sum.map(|value| (value * 15 + 1020) / 2040));
            let mut head = 0;
            for (channel, (first, second)) in coarse[0].iter().zip(&coarse[1]).enumerate() {
                let shift = 56 - channel as u32 * 8;
                head |= ((*first as u64) << 4 | *second as u64) << shift;
            }
            (head, coarse.map(|base| base.map(|value| value * 17)))
        };
        let halves = [0, 1].map(|half| shade(block, flipped, half, bases[half]));
        let error = halves[0].error + halves[1].error;
        if error < best.0 {
            let tables = (halves[0].table as u64) << 37 | (halves[1].table as u64) << 34;
            let picks = u64::from(halves[0].picks | halves[1].picks);
            best = (error, head | tables | u64::from(flipped) << 32 | picks);
        }
    }
    best.1.to_be_bytes()
}

fn shade(block: &Block, flipped: bool, half: usize, base: [i32; 3]) -> Half {
    let mut best = Half {
        table: 0,
        picks: 0,
        error: i32::MAX,
    };
    for (table, [small, large]) in SHADES.into_iter().enumerate() {
        let shades =
            [small, large, -small, -large].map(|step| base.map(|value| (value + step).clamp(0, 255)));
        let (mut picks, mut error) = (0, 0);
        for (index, texel) in block.iter().enumerate() {
            if side(index, flipped) != half {
                continue;
            }
            let distance = |shade: &[i32; 3]| {
                let square = |channel: usize| (texel[channel] - shade[channel]).pow(2);
                square(0) * 3 + square(1) * 6 + square(2)
            };
            let (mut nearest, mut least) = (0, i32::MAX);
            for (pick, shade) in shades.iter().enumerate() {
                let away = distance(shade);
                if away < least {
                    (nearest, least) = (pick as u32, away);
                }
            }
            error += least;
            picks |= (nearest >> 1) << (16 + index) | (nearest & 1) << index;
        }
        if error < best.error {
            best = Half { table, picks, error };
        }
    }
    best
}

fn single(values: &[i32; 16]) -> [u8; 8] {
    let low = values.iter().copied().min().unwrap_or(0);
    let high = values.iter().copied().max().unwrap_or(0);
    let mut best = (i32::MAX, 0);
    for (table, steps) in STEPS.iter().enumerate() {
        let (down, up) = (steps[3], steps[7]);
        let widest = (high - low + up - down - 1) / (up - down);
        for multiplier in [widest.max(1), (widest - 1).max(1)] {
            let multiplier = multiplier.min(15);
            let base = if low == high && steps[4] == 0 {
                low
            } else {
                (low + high - multiplier * (down + up) + 1) / 2
            };
            let base = base.clamp(0, 255);
            let (mut error, mut picks) = (0, 0u64);
            for value in values {
                let (mut nearest, mut least) = (0, i32::MAX);
                for (pick, step) in steps.iter().enumerate() {
                    let away = ((base + step * multiplier).clamp(0, 255) - value).pow(2);
                    if away < least {
                        (nearest, least) = (pick as u64, away);
                    }
                }
                error += least;
                picks = picks << 3 | nearest;
            }
            if error < best.0 {
                let head = (base as u64) << 56 | (multiplier as u64) << 52 | (table as u64) << 48;
                best = (error, head | picks);
            }
        }
    }
    best.1.to_be_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_have_the_sizes_the_loader_expects() {
        let picture = [90, 120, 200, 255].repeat(8 * 8);
        for kind in [
            TextureKind::Color,
            TextureKind::ColorCutout,
            TextureKind::Normal,
            TextureKind::Height,
        ] {
            let mut output = Vec::new();
            encode(&picture, [8, 8], kind, &mut output);
            assert_eq!(output.len(), kind.mip_bytes([8, 8]));
        }
    }

    #[test]
    fn a_flat_channel_is_exact() {
        let word = u64::from_be_bytes(single(&[77; 16]));
        let (base, multiplier) = ((word >> 56) as i32, (word >> 52 & 15) as i32);
        let step = STEPS[(word >> 48 & 15) as usize][(word >> 45 & 7) as usize];
        assert_eq!(base + step * multiplier, 77);
    }

    #[test]
    fn two_far_colors_use_separate_bases() {
        let block: Block = std::array::from_fn(|index| {
            if index < 8 {
                [255, 0, 0, 255]
            } else {
                [0, 0, 255, 255]
            }
        });
        let word = u64::from_be_bytes(color(&block));
        assert_eq!(word >> 32 & 3, 0);
        assert_eq!(word >> 60, 15);
        assert_eq!(word >> 40 & 15, 15);
    }
}
