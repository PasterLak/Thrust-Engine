use std::time::{Instant, SystemTime, UNIX_EPOCH};
use std::{env, fs};
use thrust_core::{Error, Result};
use thrust_gpu::{Gpu, GpuConfig};

const GENERATOR_WORD: usize = 2;
const STUDIO_AND_PARKED: [u32; 2] = [0, 0];

fn load(path: &str, stamp: u32) -> Result<Vec<u32>> {
    let bytes = fs::read(path).map_err(Error::wrap("compile_time.read", path))?;
    let mut words: Vec<u32> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|word| u32::from_le_bytes(*word))
        .collect();
    let generator = words
        .get_mut(GENERATOR_WORD)
        .ok_or_else(|| Error::new("compile_time.short", path))?;
    *generator = stamp;
    Ok(words)
}

fn main() -> Result<()> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1, |time| time.as_millis() as u32);
    let mut gpu = Gpu::new(GpuConfig { validation: false }, None::<&thrust_platform::Window>)?;
    let paths: Vec<String> = env::args().skip(1).collect();
    let start = Instant::now();
    for path in &paths {
        let shader = load(path, stamp)?;
        let begun = Instant::now();
        gpu.create_pipelines(std::slice::from_ref(&shader), &STUDIO_AND_PARKED)?;
        println!(
            "{path}: {} words, {:.1} s",
            shader.len(),
            begun.elapsed().as_secs_f32()
        );
    }
    println!("all: {:.1} s", start.elapsed().as_secs_f32());
    Ok(())
}
