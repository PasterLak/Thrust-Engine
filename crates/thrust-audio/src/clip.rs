use thrust_core::{Error, Result};

pub struct Clip {
    pub(crate) samples: Vec<f32>,
    pub(crate) rate: f32,
}

#[derive(Default)]
pub struct Playhead {
    position: f64,
    pace: f32,
}

impl Clip {
    pub fn from_wav(bytes: &[u8]) -> Result<Self> {
        let broken = |reason: &str| Error::new("audio.clip", reason.to_owned());
        if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
            return Err(broken("not a WAV file"));
        }
        let (mut rate, mut channels, mut rest) = (0.0, 0, &bytes[12..]);
        while let Some((header, body)) = rest.split_first_chunk::<8>() {
            let size = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
            let chunk = body.get(..size).ok_or_else(|| broken("cut short"))?;
            match (&header[..4], chunk) {
                (b"fmt ", [1, 0, count, 0, a, b, c, d, _, _, _, _, _, _, 16, 0, ..]) => {
                    rate = u32::from_le_bytes([*a, *b, *c, *d]) as f32;
                    channels = usize::from(*count);
                }
                (b"fmt ", _) => return Err(broken("only 16-bit PCM is supported")),
                (b"data", _) if channels > 0 && rate > 0.0 => {
                    let level = |pair: &[u8; 2]| f32::from(i16::from_le_bytes(*pair)) / 32768.0;
                    let samples = chunk
                        .chunks_exact(channels * 2)
                        .map(|frame| {
                            frame.as_chunks::<2>().0.iter().map(level).sum::<f32>() / channels as f32
                        })
                        .collect();
                    return Ok(Self { samples, rate });
                }
                _ => {}
            }
            rest = body.get(size + (size & 1)..).unwrap_or(&[]);
        }
        Err(broken("no samples"))
    }

    pub fn samples(&self) -> &[f32] {
        &self.samples
    }

    pub fn rate(&self) -> f32 {
        self.rate
    }

    pub fn seconds(&self) -> f32 {
        self.samples.len() as f32 / self.rate
    }
}

impl Playhead {
    pub fn start(&mut self, pace: f32) {
        self.position = 0.0;
        self.pace = pace;
    }

    pub fn stopped(&self) -> bool {
        self.pace == 0.0
    }

    pub fn sample(&mut self, clip: &Clip, rate: f32) -> f32 {
        let index = self.position as usize;
        let Some([from, to]) = clip.samples.get(index..index + 2).filter(|_| !self.stopped()) else {
            self.pace = 0.0;
            return 0.0;
        };
        let share = (self.position - index as f64) as f32;
        self.position += f64::from(self.pace) * f64::from(clip.rate) / f64::from(rate);
        from + (to - from) * share
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save_wav;

    #[test]
    fn saved_files_play_back_and_stop() -> Result<()> {
        let path = std::env::temp_dir().join(format!("thrust-clip-{}.wav", std::process::id()));
        save_wav(&path, &[[0.5, 0.5]; 480], 48000)?;
        let bytes = std::fs::read(&path).map_err(Error::wrap("audio.test", path.display()))?;
        std::fs::remove_file(&path).map_err(Error::wrap("audio.test", path.display()))?;
        let clip = Clip::from_wav(&bytes)?;
        assert!((clip.seconds() - 0.01).abs() < 1e-6);
        let mut head = Playhead::default();
        assert_eq!(head.sample(&clip, 48000.0), 0.0);
        head.start(2.0);
        let heard = (0..480).filter(|_| head.sample(&clip, 48000.0) > 0.49).count();
        assert!((238..=240).contains(&heard) && head.stopped());
        Ok(())
    }

    #[test]
    fn a_long_clip_keeps_its_pace_and_ends() {
        let clip = Clip {
            samples: vec![0.5; (1 << 24) + 1000],
            rate: 44100.0,
        };
        let mut head = Playhead::default();
        head.start(1.0);
        let start = (1 << 24) - 1000;
        head.position = f64::from(start);
        let heard = (0..10_000).filter(|_| head.sample(&clip, 48000.0) > 0.0).count();
        assert!((2175..=2177).contains(&heard) && head.stopped(), "{heard}");
    }

    #[test]
    fn broken_files_are_refused() {
        assert!(Clip::from_wav(b"RIFF").is_err());
        assert!(Clip::from_wav(b"RIFF\0\0\0\0WAVEdata\xff\0\0\0").is_err());
    }
}
