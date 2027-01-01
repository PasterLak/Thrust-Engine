use crate::ALLOWED;

const EXTREMES: [u64; 8] = [
    0,
    1,
    0x7f,
    0xffff,
    0x7fff_ffff,
    0x8000_0000,
    0xffff_ffff,
    u64::MAX - 64,
];

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = self.0;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((value ^ (value >> 31)) % sides.max(1) as u64) as usize
    }
}

fn hurt(bytes: &mut Vec<u8>, dice: &mut Dice) {
    if bytes.is_empty() {
        return;
    }
    let near = [64, 512, bytes.len()][dice.roll(3)].min(bytes.len());
    let place = dice.roll(near);
    match dice.roll(8) {
        0 | 1 => bytes[place] = dice.roll(256) as u8,
        2 | 3 => bytes[place] ^= 1 << dice.roll(8),
        4 | 5 => {
            let size = [2, 4, 8][dice.roll(3)];
            let value = EXTREMES[dice.roll(EXTREMES.len())].to_le_bytes();
            for (byte, value) in bytes[place / size * size..].iter_mut().zip(&value[..size]) {
                *byte = *value;
            }
        }
        6 => bytes.truncate(dice.roll(bytes.len())),
        _ => {
            let end = (place + 1 + dice.roll(16)).min(bytes.len());
            if dice.roll(2) == 0 {
                bytes.drain(place..end);
            } else {
                let again = bytes[place..end].to_vec();
                bytes.splice(place..place, again);
            }
        }
    }
}

struct Round(usize);

impl Drop for Round {
    fn drop(&mut self) {
        ALLOWED.set(usize::MAX);
        if std::thread::panicking() {
            println!("harm: round {} of this sample fails", self.0);
        }
    }
}

pub fn harm(sample: &[u8], rounds: usize, most_bytes: usize, mut read: impl FnMut(&[u8])) {
    let mut round = Round(0);
    for index in 0..rounds {
        round.0 = index;
        let mut dice = Dice(index as u64);
        let mut bytes = sample.to_vec();
        for _ in 0..1 + dice.roll(3) {
            hurt(&mut bytes, &mut dice);
        }
        ALLOWED.set(most_bytes);
        read(&bytes);
        ALLOWED.set(usize::MAX);
    }
}

pub fn harm_text(sample: &str, rounds: usize, most_bytes: usize, mut read: impl FnMut(&str)) {
    harm(sample.as_bytes(), rounds, most_bytes, |bytes| {
        read(&String::from_utf8_lossy(bytes))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn careless(bytes: &[u8]) -> usize {
        let count = bytes.first().map_or(0, |count| usize::from(*count));
        bytes[1..][..count].iter().map(|byte| usize::from(*byte)).sum()
    }

    #[test]
    fn a_planted_error_is_found() {
        let sample = [3, 1, 2, 3];
        assert_eq!(careless(&sample), 6);
        let found = std::thread::spawn(move || {
            harm(&sample, 200, 1 << 20, |bytes| {
                careless(bytes);
            });
        });
        assert!(found.join().is_err());
    }

    #[test]
    fn a_careful_reader_passes_and_damage_repeats() {
        let run = || {
            let mut seen = Vec::new();
            harm(b"a small file", 50, usize::MAX, |bytes| seen.push(bytes.to_vec()));
            seen
        };
        assert_eq!(run(), run());
        assert!(run().iter().filter(|bytes| *bytes != b"a small file").count() > 40);
    }
}
