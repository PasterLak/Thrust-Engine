use std::path::Path;
use thrust_core::math::{Mat3, Quat, Vec3};
use thrust_core::{Error, Result};

const LARGEST: usize = 1 << 22;
const LEAST_OPACITY: f32 = 1.0 / 255.0;
const FIRST_HARMONIC: f32 = 0.282_094_8;
const MOST_HEADER: usize = 1 << 16;
const PLAIN_BYTES: usize = 32;
const NAMES: [&str; 14] = [
    "x", "y", "z", "scale_0", "scale_1", "scale_2", "rot_0", "rot_1", "rot_2", "rot_3", "f_dc_0", "f_dc_1",
    "f_dc_2", "opacity",
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Splat {
    pub place: Vec3,
    pub scale: Vec3,
    pub turn: Quat,
    pub color: [f32; 3],
    pub opacity: f32,
}

#[derive(Clone, Default)]
pub struct Splats {
    pub records: Vec<[u32; 8]>,
}

fn broken(name: &str, reason: &str) -> Error {
    Error::new("asset.splats", format!("{name}: {reason}"))
}

fn pair(low: f32, high: f32) -> u32 {
    let part = |value: f32| (value.clamp(-1.0, 1.0) * 32767.0).round() as i16 as u16;
    u32::from(part(low)) | u32::from(part(high)) << 16
}

impl Splat {
    fn record(&self) -> Option<[u32; 8]> {
        let whole = self.turn.length_squared();
        let numbers = self.place.is_finite() && self.scale.is_finite() && whole.is_finite() && whole > 0.0;
        if !numbers || self.opacity.is_nan() || self.opacity < LEAST_OPACITY {
            return None;
        }
        let turn = Mat3::from_quat(self.turn.normalize());
        let sides = turn * Mat3::from_diagonal(self.scale);
        let spread = sides * sides.transpose();
        let [x, y, z] = [spread.x_axis, spread.y_axis, spread.z_axis];
        let most = x.x.max(y.y).max(z.z);
        if !most.is_finite() || most <= 0.0 {
            return None;
        }
        let [x, y, z] = [x, y, z].map(|axis| axis / most);
        let [red, green, blue] = self.color;
        let color = [red, green, blue, self.opacity].map(|part| (part.clamp(0.0, 1.0) * 255.0).round() as u8);
        let place = self.place.to_array().map(f32::to_bits);
        Some([
            place[0],
            place[1],
            place[2],
            u32::from_le_bytes(color),
            pair(x.x, x.y),
            pair(x.z, y.y),
            pair(y.z, z.z),
            most.to_bits(),
        ])
    }
}

fn float(bytes: &[u8], at: usize) -> Option<f32> {
    Some(f32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

struct Header {
    count: usize,
    stride: usize,
    places: [usize; NAMES.len()],
    start: usize,
}

fn size_of_kind(kind: &str) -> Option<usize> {
    Some(match kind {
        "char" | "uchar" | "int8" | "uint8" => 1,
        "short" | "ushort" | "int16" | "uint16" => 2,
        "int" | "uint" | "float" | "int32" | "uint32" | "float32" => 4,
        "double" | "float64" => 8,
        _ => return None,
    })
}

fn header(bytes: &[u8], name: &str) -> Result<Header> {
    const END: &[u8] = b"end_header\n";
    let head = &bytes[..bytes.len().min(MOST_HEADER)];
    let end = head.windows(END.len()).position(|part| part == END);
    let start = end.ok_or_else(|| broken(name, "the header has no end"))? + END.len();
    let text = std::str::from_utf8(&bytes[..start]).map_err(|_| broken(name, "the header is no text"))?;
    let (mut count, mut stride, mut places) = (None, 0, [None; NAMES.len()]);
    let mut inside = false;
    for line in text.lines() {
        let words: Vec<_> = line.split_whitespace().collect();
        match words[..] {
            ["format", format, _] if format != "binary_little_endian" => {
                return Err(broken(name, "only binary little endian files are read"));
            }
            ["element", "vertex", number] => {
                count = number.parse().ok();
                inside = true;
            }
            ["element", ..] if count.is_none() => {
                return Err(broken(
                    name,
                    "something comes before the splats, a packed file is not read",
                ));
            }
            ["element", ..] => inside = false,
            ["property", kind, property] if inside => {
                if let Some(index) = NAMES.iter().position(|known| *known == property)
                    && matches!(kind, "float" | "float32")
                {
                    places[index] = Some(stride);
                }
                stride += size_of_kind(kind).ok_or_else(|| broken(name, "unknown kind of number"))?;
            }
            ["property", ..] if inside => return Err(broken(name, "splats with lists are not read")),
            _ => {}
        }
    }
    let count = count.ok_or_else(|| broken(name, "no splats inside"))?;
    let mut found = [0; NAMES.len()];
    for ((found, place), wanted) in found.iter_mut().zip(places).zip(NAMES) {
        *found = place.ok_or_else(|| broken(name, &format!("no splats, `{wanted}` is missing")))?;
    }
    Ok(Header {
        count,
        stride,
        places: found,
        start,
    })
}

fn trained(bytes: &[u8], places: &[usize; NAMES.len()]) -> Option<Splat> {
    let mut found = [0.0; NAMES.len()];
    for (value, place) in found.iter_mut().zip(places) {
        *value = float(bytes, *place)?;
    }
    let [x, y, z, a, b, c, w, i, j, k, red, green, blue, opacity] = found;
    Some(Splat {
        place: Vec3::new(x, y, z),
        scale: Vec3::new(a, b, c).exp(),
        turn: Quat::from_xyzw(i, j, k, w),
        color: [red, green, blue].map(|part| 0.5 + FIRST_HARMONIC * part),
        opacity: 1.0 / (1.0 + (-opacity).exp()),
    })
}

fn plain(bytes: &[u8]) -> Option<Splat> {
    let vector = |at| {
        Some(Vec3::new(
            float(bytes, at)?,
            float(bytes, at + 4)?,
            float(bytes, at + 8)?,
        ))
    };
    let part = |at: usize| Some(f32::from(*bytes.get(at)?));
    let turn = |at| Some((part(at)? - 128.0) / 128.0);
    Some(Splat {
        place: vector(0)?,
        scale: vector(12)?,
        turn: Quat::from_xyzw(turn(29)?, turn(30)?, turn(31)?, turn(28)?),
        color: [part(24)? / 255.0, part(25)? / 255.0, part(26)? / 255.0],
        opacity: part(27)? / 255.0,
    })
}

impl Splats {
    pub fn load(path: &Path) -> Result<Self> {
        let bytes = std::fs::read(path).map_err(Error::wrap("asset.splats", path.display()))?;
        Self::read(&bytes, &path.to_string_lossy())
    }

    pub fn read(bytes: &[u8], name: &str) -> Result<Self> {
        if bytes.starts_with(b"ply") {
            let header = header(bytes, name)?;
            let body = &bytes[header.start..];
            if header
                .stride
                .checked_mul(header.count)
                .is_none_or(|whole| whole > body.len())
            {
                return Err(broken(name, "the file is cut off"));
            }
            let rows = body.chunks_exact(header.stride).take(header.count);
            return Self::collect(rows.filter_map(|row| trained(row, &header.places)), name);
        }
        if bytes.is_empty() || !bytes.len().is_multiple_of(PLAIN_BYTES) {
            return Err(broken(name, "neither a PLY nor a SPLAT file"));
        }
        Self::collect(
            bytes
                .as_chunks::<PLAIN_BYTES>()
                .0
                .iter()
                .filter_map(|splat| plain(splat)),
            name,
        )
    }

    pub fn collect(splats: impl Iterator<Item = Splat>, name: &str) -> Result<Self> {
        let mut records = Vec::new();
        for record in splats.filter_map(|splat| splat.record()) {
            if records.len() == LARGEST {
                return Err(broken(name, "more than 4 194 304 splats"));
            }
            records.push(record);
        }
        if records.is_empty() {
            return Err(broken(name, "no splat to see"));
        }
        records.shrink_to_fit();
        Ok(Self { records })
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }

    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    pub fn places(&self) -> impl Iterator<Item = Vec3> + '_ {
        let bits = f32::from_bits;
        self.records
            .iter()
            .map(move |record| Vec3::new(bits(record[0]), bits(record[1]), bits(record[2])))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(rows: &[[f32; 14]]) -> Vec<u8> {
        let mut text = format!(
            "ply\nformat binary_little_endian 1.0\nelement vertex {}\n",
            rows.len()
        );
        text += "property uchar label\n";
        for name in NAMES {
            text += &format!("property float {name}\n");
        }
        let mut bytes = (text + "end_header\n").into_bytes();
        for row in rows {
            bytes.push(7);
            bytes.extend(row.iter().flat_map(|value| value.to_le_bytes()));
        }
        bytes
    }

    const ROW: [f32; 14] = [
        1.0, 2.0, 3.0, 0.0, -20.0, -20.0, 1.0, 0.0, 0.0, 0.0, 0.0, 100.0, -100.0, 50.0,
    ];

    #[test]
    fn a_trained_file_gives_places_colors_and_shapes() {
        let splats = Splats::read(&file(&[ROW]), "a").unwrap();
        let record = splats.records[0];
        assert_eq!(splats.places().next(), Some(Vec3::new(1.0, 2.0, 3.0)));
        assert_eq!(record[3].to_le_bytes(), [128, 255, 0, 255]);
        assert_eq!((record[4], f32::from_bits(record[7])), (32767, 1.0));
        let mut turned = ROW;
        (turned[6], turned[9]) = (0.5f32.sqrt(), 0.5f32.sqrt());
        let record = Splats::read(&file(&[turned]), "a").unwrap().records[0];
        assert_eq!((record[4] & 0xffff, record[5] >> 16), (0, 32767));
    }

    #[test]
    fn splats_that_cannot_be_seen_are_left_out() {
        let (mut lost, mut clear) = (ROW, ROW);
        (lost[0], clear[13]) = (f32::NAN, -50.0);
        let splats = Splats::read(&file(&[lost, ROW, clear]), "a").unwrap();
        assert_eq!(splats.len(), 1);
        assert!(Splats::read(&file(&[clear]), "a").is_err());
    }

    #[test]
    fn the_short_format_is_read_too() {
        let mut bytes = Vec::new();
        for value in [1.0f32, 2.0, 3.0, 0.1, 0.1, 0.1] {
            bytes.extend(value.to_le_bytes());
        }
        bytes.extend([255, 0, 0, 255, 255, 128, 128, 128]);
        let splats = Splats::read(&bytes, "a").unwrap();
        assert_eq!(splats.records[0][3].to_le_bytes(), [255, 0, 0, 255]);
        assert!(Splats::read(&bytes[1..], "a").is_err());
    }

    #[test]
    fn damaged_files_are_refused() {
        let whole = file(&[ROW, ROW]);
        for bytes in [&whole[..whole.len() - 1], &whole[..40], b"ply\nend_header\n", b""] {
            assert!(Splats::read(bytes, "a").is_err());
        }
        let text = String::from_utf8_lossy(&whole[..60]).replace("vertex", "chunk");
        assert!(Splats::read(&[text.as_bytes(), b"\nend_header\n"].concat(), "a").is_err());
        thrust_counting::harm(&whole, 20_000, 1 << 24, |bytes| {
            let _ = Splats::read(bytes, "a");
        });
    }
}
