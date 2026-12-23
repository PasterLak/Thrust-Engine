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

#[cfg(test)]
mod tests {
    use super::*;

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
