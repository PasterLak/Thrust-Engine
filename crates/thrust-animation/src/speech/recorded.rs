use super::mouth::plain;
use thrust_asset::{Channel, Clip, Interpolation, Track};
use thrust_core::{Error, Result};

const EXTRA: [&str; 3] = ["timecode", "blendshapecount", "time"];

pub fn expressions<T: AsRef<str>>(table: &str, names: &[T], rate: f32) -> Result<Clip> {
    let broken = |reason: String| Error::new("animation.expressions", reason);
    let mut lines = table.lines().filter(|line| !line.trim().is_empty());
    let head = lines.next().ok_or_else(|| broken("an empty table".into()))?;
    let names: Vec<String> = names.iter().map(|name| plain(name.as_ref())).collect();
    let columns: Vec<Option<usize>> = head
        .split(',')
        .map(|column| {
            let column = plain(column);
            let known = !EXTRA.contains(&column.as_str());
            names.iter().position(|name| known && *name == column)
        })
        .collect();
    if columns.iter().all(Option::is_none) {
        return Err(broken("no column has the name of a morph target".into()));
    }
    let mut values = Vec::new();
    let mut frames = 0;
    for (row, line) in lines.enumerate() {
        let first = values.len();
        values.resize(first + names.len(), 0.0);
        let mut cells = line.split(',');
        for column in &columns {
            let cell = cells.next().unwrap_or("");
            if let Some(morph) = column {
                let value: f32 = cell
                    .trim()
                    .parse()
                    .map_err(|_| broken(format!("row {} holds {cell:?}", row + 2)))?;
                values[first + morph] = value;
            }
        }
        frames += 1;
    }
    if frames == 0 || rate <= 0.0 {
        return Err(broken("no rows, or no rate".into()));
    }
    Ok(Clip {
        name: String::from("expressions"),
        duration: (frames - 1) as f32 / rate,
        tracks: vec![Track {
            joint: 0,
            times: (0..frames).map(|frame| frame as f32 / rate).collect(),
            interpolation: Interpolation::Linear,
            channel: Channel::Morphs {
                first: 0,
                count: names.len(),
                values,
            },
        }],
    })
}
