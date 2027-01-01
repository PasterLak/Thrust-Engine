use thrust_core::{Error, Result};

pub const PROFILE_COLUMNS: usize = 32;
pub const PROFILE_ROWS: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub struct LightProfile {
    pub strengths: Vec<f32>,
}

fn damaged(what: &str) -> Error {
    Error::new("asset.light_profile", what.to_owned())
}

impl LightProfile {
    pub fn from_shape(shape: impl Fn(f32, f32) -> f32) -> Self {
        let mut strengths = Vec::with_capacity(PROFILE_COLUMNS * PROFILE_ROWS);
        for row in 0..PROFILE_ROWS {
            for column in 0..PROFILE_COLUMNS {
                let down = row as f32 / (PROFILE_ROWS - 1) as f32 * 180.0;
                strengths.push(shape(down, column as f32 / PROFILE_COLUMNS as f32 * 360.0).max(0.0));
            }
        }
        let peak = strengths.iter().copied().fold(0.0, f32::max).max(1e-6);
        for strength in &mut strengths {
            *strength /= peak;
        }
        Self { strengths }
    }

    pub fn parse(text: &str) -> Result<Self> {
        let start = text.find("TILT=").ok_or_else(|| damaged("no TILT line"))?;
        let (tilt, rest) = text[start..]
            .split_once('\n')
            .ok_or_else(|| damaged("nothing after TILT"))?;
        if tilt.trim() != "TILT=NONE" {
            return Err(damaged("only TILT=NONE is supported"));
        }
        let numbers = rest
            .split(|letter: char| letter.is_whitespace() || letter == ',')
            .filter(|word| !word.is_empty())
            .map(|word| word.parse::<f32>().ok().filter(|value| value.is_finite()))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| damaged("a value is not a number"))?;
        let (head, values) = numbers
            .split_first_chunk::<13>()
            .ok_or_else(|| damaged("the header is incomplete"))?;
        let (rows, columns) = (head[3] as usize, head[4] as usize);
        if head[5] as i32 != 1 {
            return Err(damaged("only type C photometry is supported"));
        }
        if rows < 2
            || columns == 0
            || rows.max(columns) > 4096
            || values.len() < rows + columns + rows * columns
        {
            return Err(damaged("the table is incomplete"));
        }
        let (downs, values) = values.split_at(rows);
        let (turns, values) = values.split_at(columns);
        let rising = |angles: &[f32]| angles.windows(2).all(|pair| pair[0] < pair[1]);
        if !rising(downs) || !rising(turns) {
            return Err(damaged("angles are out of order"));
        }
        let last = turns[columns - 1];
        let fold = |turn: f32| match last as i32 {
            0 => 0.0,
            90 => 90.0 - (turn % 180.0 - 90.0).abs(),
            180 => 180.0 - (turn - 180.0).abs(),
            _ => turn,
        };
        Ok(Self::from_shape(|down, turn| {
            if down < downs[0] || down > downs[rows - 1] {
                return 0.0;
            }
            let (row, along) = find(downs, down);
            let (column, across) = find(turns, fold(turn));
            let value =
                |column: usize, row: usize| values[column.min(columns - 1) * rows + row.min(rows - 1)];
            let side = |column| value(column, row) * (1.0 - along) + value(column, row + 1) * along;
            side(column) * (1.0 - across) + side(column + 1) * across
        }))
    }
}

fn find(angles: &[f32], angle: f32) -> (usize, f32) {
    let next = angles.partition_point(|known| *known <= angle);
    let index = next.saturating_sub(1);
    match angles.get(index + 1) {
        Some(end) => (
            index,
            ((angle - angles[index]) / (end - angles[index])).clamp(0.0, 1.0),
        ),
        None => (index, 0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_symmetric_file_fills_every_direction() {
        let text =
            "IESNA:LM-63-2002\n[TEST] x\nTILT=NONE\n1 1000 1 3 1 1 2 0 0 0\n1 1 50\n0 45 90\n0\n100 50 0\n";
        let profile = LightProfile::parse(text).unwrap();
        assert_eq!(profile.strengths.len(), PROFILE_COLUMNS * PROFILE_ROWS);
        let at = |row: usize, column: usize| profile.strengths[row * PROFILE_COLUMNS + column];
        assert_eq!((at(0, 0), at(0, 17), at(63, 0)), (1.0, 1.0, 0.0));
        assert!((at(16, 9) - 0.49).abs() < 0.02, "{}", at(16, 9));
    }

    #[test]
    fn quarter_tables_mirror_and_broken_files_fail() {
        let head = "TILT=NONE\n1 1000 1 2 2 1 2 0 0 0 1 1 50 ";
        let profile = LightProfile::parse(&format!("{head} 0 180 0 90 10 10 20 20")).unwrap();
        let at = |column: usize| profile.strengths[column];
        for (column, expected) in [(0, 0.5), (8, 1.0), (16, 0.5), (24, 1.0)] {
            assert!((at(column) - expected).abs() < 1e-5);
        }
        assert!((at(4) - at(12)).abs() < 1e-5);
        assert!(LightProfile::parse(&format!("{head} 0 180 0 90 10")).is_err());
        assert!(LightProfile::parse("TILT=INCLUDE\n1").is_err());
        assert!(LightProfile::parse("nothing").is_err());
        thrust_counting::harm_text(
            &format!("{head} 0 180 0 90 10 10 20 20"),
            20_000,
            1 << 24,
            |text| {
                let _ = LightProfile::parse(text);
            },
        );
    }
}
