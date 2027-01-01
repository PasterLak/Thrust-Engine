#![cfg(feature = "music")]

use thrust_audio::Clip;
use thrust_counting::harm;

const MOST: usize = 1 << 29;

fn listen(sample: &[u8]) {
    assert!(Clip::decode(sample).is_ok());
    harm(sample, 60, MOST, |bytes| {
        let _ = Clip::decode(bytes);
    });
}

#[test]
fn a_damaged_ogg_does_no_harm() {
    listen(include_bytes!("music/tone.ogg"));
}

#[test]
fn a_damaged_mp3_does_no_harm() {
    listen(include_bytes!("music/tone.mp3"));
}

#[test]
fn a_damaged_flac_does_no_harm() {
    listen(include_bytes!("music/tone.flac"));
}
