use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;
use thrust_core::{Error, Result};

pub type Note = (String, String);

pub fn save_png(path: &Path, size: [u32; 2], rgba: &[u8]) -> Result<()> {
    save_png_with_notes(path, size, rgba, &[])
}

pub fn save_png_with_notes(path: &Path, size: [u32; 2], rgba: &[u8], notes: &[Note]) -> Result<()> {
    let failed = || Error::wrap("asset.save", path.display());
    let file = File::create(path).map_err(Error::wrap("asset.save", path.display()))?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), size[0], size[1]);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    for (name, text) in notes {
        encoder
            .add_text_chunk(name.clone(), text.clone())
            .map_err(failed())?;
    }
    let mut writer = encoder.write_header().map_err(failed())?;
    writer.write_image_data(rgba).map_err(failed())?;
    writer.finish().map_err(failed())
}

pub fn read_png_notes(path: &Path) -> Result<Vec<Note>> {
    let file = File::open(path).map_err(Error::wrap("asset.notes", path.display()))?;
    let reader = png::Decoder::new(BufReader::new(file))
        .read_info()
        .map_err(Error::wrap("asset.notes", path.display()))?;
    let notes = &reader.info().uncompressed_latin1_text;
    Ok(notes
        .iter()
        .map(|note| (note.keyword.clone(), note.text.clone()))
        .collect())
}

pub fn save_hdr(path: &Path, size: [u32; 2], light: &[[f32; 3]]) -> Result<()> {
    check_light(path, size, light)?;
    let file = File::create(path).map_err(Error::wrap("asset.save", path.display()))?;
    let pixels: Vec<_> = light.iter().map(|color| image::Rgb(*color)).collect();
    image::codecs::hdr::HdrEncoder::new(BufWriter::new(file))
        .encode(&pixels, size[0] as usize, size[1] as usize)
        .map_err(Error::wrap("asset.save", path.display()))
}

pub fn save_pfm(path: &Path, size: [u32; 2], light: &[[f32; 3]]) -> Result<()> {
    check_light(path, size, light)?;
    let mut bytes = format!("PF\n{} {}\n-1.0\n", size[0], size[1]).into_bytes();
    for row in light.chunks_exact(size[0] as usize).rev() {
        bytes.extend(row.as_flattened().iter().flat_map(|value| value.to_le_bytes()));
    }
    std::fs::write(path, bytes).map_err(Error::wrap("asset.save", path.display()))
}

pub fn load_pfm(path: &Path) -> Result<([u32; 2], Vec<[f32; 3]>)> {
    let bytes = std::fs::read(path).map_err(Error::wrap("asset.light", path.display()))?;
    decode_pfm(&bytes)
        .ok_or_else(|| Error::new("asset.light", format!("{} is not a colour PFM", path.display())))
}

fn decode_pfm(bytes: &[u8]) -> Option<([u32; 2], Vec<[f32; 3]>)> {
    let mut parts = bytes.splitn(4, |byte| *byte == b'\n');
    let mut line = || std::str::from_utf8(parts.next()?).ok().map(str::trim);
    if line()? != "PF" {
        return None;
    }
    let (width, height) = line()?.split_once(' ')?;
    let size: [u32; 2] = [width.parse().ok()?, height.parse().ok()?];
    let scale: f32 = line()?.parse().ok()?;
    let row = size[0] as usize * 12;
    let pixels = parts.next()?;
    if row == 0 || Some(pixels.len()) != row.checked_mul(size[1] as usize) {
        return None;
    }
    let read = |bytes: &[u8; 4]| match scale < 0.0 {
        true => f32::from_le_bytes(*bytes),
        false => f32::from_be_bytes(*bytes),
    };
    let light = pixels
        .chunks_exact(row)
        .rev()
        .flat_map(|row| row.as_chunks::<4>().0.as_chunks::<3>().0)
        .map(|color| [0, 1, 2].map(|channel| read(&color[channel])))
        .collect();
    Some((size, light))
}

fn check_light(path: &Path, size: [u32; 2], light: &[[f32; 3]]) -> Result<()> {
    if size.contains(&0) || light.len() != size[0] as usize * size[1] as usize {
        return Err(Error::new(
            "asset.save",
            format!("{}: {} values do not fill {size:?}", path.display(), light.len()),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_survives_both_formats() {
        let folder = std::env::temp_dir();
        let name = |end: &str| folder.join(format!("thrust-light-{}.{end}", std::process::id()));
        let light: Vec<[f32; 3]> = (0..12 * 5)
            .map(|index| [index as f32 * 0.5, 100.0, 1.0 / (index + 1) as f32])
            .collect();
        let (pfm, hdr) = (name("pfm"), name("hdr"));
        save_pfm(&pfm, [12, 5], &light).unwrap();
        save_hdr(&hdr, [12, 5], &light).unwrap();
        let exact = load_pfm(&pfm).unwrap();
        let close = image::open(&hdr).unwrap().into_rgb32f();
        std::fs::remove_file(&pfm).unwrap();
        std::fs::remove_file(&hdr).unwrap();
        assert_eq!(exact, ([12, 5], light.clone()));
        for (found, wanted) in close.pixels().zip(&light) {
            assert!((found.0[0] - wanted[0]).abs() <= 1.0, "{found:?} {wanted:?}");
        }
        assert!(save_pfm(&pfm, [3, 3], &light).is_err());
        assert!(decode_pfm(b"PF\n4 4\n-1.0\nshort").is_none());
        let pfm = [b"PF\n2 1\n-1.0\n", [7; 24].as_slice()].concat();
        assert!(decode_pfm(&pfm).is_some());
        thrust_counting::harm(&pfm, 20_000, 1 << 20, |bytes| {
            decode_pfm(bytes);
        });
    }

    #[test]
    fn notes_and_pixels_survive_the_file() {
        let path = std::env::temp_dir().join(format!("thrust-notes-{}.png", std::process::id()));
        let notes = [("Shot".to_string(), "eye=1.5,2,-3 yaw=0.25".to_string())];
        let pixels: Vec<u8> = (0..4 * 3 * 2).collect();
        save_png_with_notes(&path, [3, 2], &pixels, &notes).unwrap();
        let read = read_png_notes(&path).unwrap();
        let picture = image::open(&path).unwrap().into_rgba8();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(read, notes);
        assert_eq!(picture.into_raw(), pixels);
    }
}
