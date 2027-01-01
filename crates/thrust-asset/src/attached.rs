use crate::scene_file::open_gltf;
use std::borrow::Cow;
use std::fs;
use std::path::{Path, PathBuf};
use thrust_core::{Error, Result};

pub(crate) fn local_path(uri: &str) -> String {
    let mut bytes = Vec::with_capacity(uri.len());
    let mut rest = uri.as_bytes();
    while let Some((first, tail)) = rest.split_first() {
        let digit = |index: usize| char::from(*tail.get(index)?).to_digit(16);
        match (*first, digit(0), digit(1)) {
            (b'%', Some(high), Some(low)) => {
                bytes.push((high * 16 + low) as u8);
                rest = &tail[2..];
            }
            _ => {
                bytes.push(*first);
                rest = tail;
            }
        }
    }
    String::from_utf8(bytes).unwrap_or_else(|_| uri.to_owned())
}

pub(crate) fn picture_name(model: &str, index: usize) -> String {
    format!("{model}#{index}")
}

pub(crate) fn picture_uri(model: &str, index: usize) -> String {
    picture_name(&model.replace('%', "%25"), index)
}

fn inside_name(path: &Path) -> Option<(PathBuf, &str)> {
    let (model, part) = path.file_name()?.to_str()?.rsplit_once('#')?;
    let ending = Path::new(model).extension()?.to_str()?;
    let known = ["glb", "gltf"]
        .iter()
        .any(|known| ending.eq_ignore_ascii_case(known));
    known.then(|| (path.with_file_name(model), part))
}

fn inside(path: &Path) -> Option<(PathBuf, usize)> {
    let (model, part) = inside_name(path)?;
    Some((model, part.parse().ok()?))
}

pub(crate) fn is_attached(path: &Path) -> bool {
    file_on_disk(path) != path
}

pub(crate) fn file_on_disk(path: &Path) -> Cow<'_, Path> {
    match inside_name(path) {
        Some((model, part)) if part.parse::<usize>().is_ok() || Blend::parse(part).is_some() => {
            Cow::Owned(model)
        }
        _ => Cow::Borrowed(path),
    }
}

fn from_base64(text: &str) -> Option<Vec<u8>> {
    let text = text.trim_end_matches('=');
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3 + 2);
    let (mut held, mut bits) = (0u32, 0);
    for letter in text.bytes() {
        let value = match letter {
            b'A'..=b'Z' => letter - b'A',
            b'a'..=b'z' => letter - b'a' + 26,
            b'0'..=b'9' => letter - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        held = held << 6 | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((held >> bits) as u8);
            held &= (1 << bits) - 1;
        }
    }
    Some(bytes)
}

fn from_uri(uri: &str, folder: &Path) -> Result<Vec<u8>> {
    if let Some(data) = uri.strip_prefix("data:") {
        let text = data.split_once(";base64,").map(|(_, text)| text);
        return text
            .and_then(from_base64)
            .ok_or_else(|| Error::new("asset.gltf", "data within the text is damaged"));
    }
    let file = folder.join(local_path(uri));
    fs::read(&file).map_err(Error::wrap("asset.missing", file.display()))
}

pub(crate) fn buffer_bytes(uri: Option<&str>, blob: Option<&[u8]>, folder: &Path) -> Result<Vec<u8>> {
    match uri {
        Some(uri) => from_uri(uri, folder),
        None => blob
            .map(<[u8]>::to_vec)
            .ok_or_else(|| Error::new("asset.gltf", "the binary chunk is missing")),
    }
}

pub(crate) fn picture_bytes(path: &Path) -> Result<Vec<u8>> {
    let Some((model, index)) = inside(path) else {
        return fs::read(path).map_err(Error::wrap("asset.image", path.display()));
    };
    let missing = || Error::new("asset.image", format!("{} is not in the file", path.display()));
    let folder = model.parent().unwrap_or(Path::new("."));
    let gltf::Gltf { document, blob } = open_gltf(&model)?;
    let root = document.into_json();
    let picture = root.images.get(index).ok_or_else(missing)?;
    if let Some(uri) = &picture.uri {
        return from_uri(uri, folder);
    }
    let view = picture
        .buffer_view
        .and_then(|view| root.buffer_views.get(view.value()));
    let view = view.ok_or_else(missing)?;
    let buffer = root.buffers.get(view.buffer.value()).ok_or_else(missing)?;
    let bytes = buffer_bytes(buffer.uri.as_deref(), blob.as_deref(), folder)?;
    let start = view.byte_offset.map_or(0, |offset| offset.0 as usize);
    let end = start
        .checked_add(view.byte_length.0 as usize)
        .ok_or_else(missing)?;
    bytes.get(start..end).map(<[u8]>::to_vec).ok_or_else(missing)
}

mod blend;
pub(crate) use blend::{Blend, blend_pictures, open_blend};

#[cfg(test)]
mod tests;
