pub const WIDTH: f32 = 4.0;
pub const HEIGHT: f32 = 6.0;
pub const ADVANCE: f32 = 5.6;

pub fn strokes(letter: char) -> &'static str {
    match letter.to_ascii_uppercase() {
        'A' => "0004264440 0242",
        'B' => "00063645443303 3342413000",
        'C' => "4536160501103041",
        'D' => "00062644422000",
        'E' => "46060040 0333",
        'F' => "460600 0333",
        'G' => "45361605011030414323",
        'H' => "0006 4046 0343",
        'I' => "1636 2620 1030",
        'J' => "4641301001",
        'K' => "0006 460340",
        'L' => "060040",
        'M' => "0006234640",
        'N' => "00064046",
        'O' | '0' => "103041453616050110",
        'P' => "00063645443303",
        'Q' => "103041453616050110 2240",
        'R' => "00063645443303 2340",
        'S' => "453616050413334241301001",
        'T' => "0646 2620",
        'U' => "060110304146",
        'V' => "062046",
        'W' => "0610243046",
        'X' => "0046 0640",
        'Y' => "062346 2320",
        'Z' => "06460040",
        '1' => "152620 1030",
        '2' => "05163645440040",
        '3' => "05163645443313 334241301001",
        '4' => "30360242",
        '5' => "460603334241301001",
        '6' => "4536160501103041423303",
        '7' => "064610",
        '8' => "13334445361605041302011030414233",
        '9' => "0110304145361605041343",
        '.' => "2021",
        ',' => "2110",
        ':' => "2122 2425",
        '-' => "1333",
        '+' => "0343 2125",
        '/' => "0046",
        '%' => "0046 0605 4041",
        '!' => "2623 2120",
        '\'' => "2624",
        '*' => "1234 1432",
        '>' => "053301",
        '<' => "453341",
        '?' => "0516364544332322 2120",
        _ => "",
    }
}

pub fn segments(letter: char) -> impl Iterator<Item = [[f32; 2]; 2]> {
    let point = |pair: &[u8]| [f32::from(pair[0] - b'0'), f32::from(pair[1] - b'0')];
    strokes(letter).split(' ').flat_map(move |stroke| {
        stroke
            .as_bytes()
            .windows(4)
            .step_by(2)
            .map(move |pairs| [point(&pairs[..2]), point(&pairs[2..])])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_glyph_has_whole_points_inside_its_cell() {
        for code in 32..127u8 {
            let letter = char::from(code);
            for stroke in strokes(letter).split(' ') {
                assert_eq!(stroke.len() % 2, 0, "{letter}");
            }
            for [from, to] in segments(letter) {
                for [x, y] in [from, to] {
                    assert!(x <= WIDTH && y <= HEIGHT, "{letter}");
                }
                assert_ne!(from, to, "{letter}");
            }
        }
        assert!(
            ('A'..='Z')
                .chain('0'..='9')
                .all(|letter| !strokes(letter).is_empty())
        );
    }
}
