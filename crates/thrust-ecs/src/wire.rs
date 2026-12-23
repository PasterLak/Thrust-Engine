use thrust_core::{Error, Result};

pub(crate) fn corrupt(reason: &str) -> Error {
    Error::new(
        "ecs.bad_snapshot",
        format_args!("the snapshot is damaged: {reason}"),
    )
}

pub(crate) fn put_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

pub(crate) fn put_u64(out: &mut Vec<u8>, value: u64) {
    out.extend_from_slice(&value.to_le_bytes());
}

pub(crate) fn put_text(out: &mut Vec<u8>, text: &str) {
    put_u32(out, text.len() as u32);
    out.extend_from_slice(text.as_bytes());
}

fn take<'a>(input: &mut &'a [u8], bytes: usize) -> Result<&'a [u8]> {
    input
        .split_off(..bytes)
        .ok_or_else(|| corrupt("it ends too early"))
}

pub(crate) fn take_u32(input: &mut &[u8]) -> Result<u32> {
    let mut bytes = [0; 4];
    bytes.copy_from_slice(take(input, 4)?);
    Ok(u32::from_le_bytes(bytes))
}

pub(crate) fn take_u64(input: &mut &[u8]) -> Result<u64> {
    let mut bytes = [0; 8];
    bytes.copy_from_slice(take(input, 8)?);
    Ok(u64::from_le_bytes(bytes))
}

pub(crate) fn take_text<'a>(input: &mut &'a [u8]) -> Result<&'a str> {
    let bytes = take_u32(input)? as usize;
    std::str::from_utf8(take(input, bytes)?).map_err(|_| corrupt("a name is not text"))
}
