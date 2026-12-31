pub fn tidy(value: f64, digits: usize) -> String {
    let text = format!("{value:.digits$}");
    let text = if digits == 0 {
        text.as_str()
    } else {
        text.trim_end_matches('0').trim_end_matches('.')
    };
    if text == "-0" { "0".into() } else { text.into() }
}

pub fn calculate(text: &str) -> Option<f64> {
    let text: String = text.chars().filter(|letter| !letter.is_whitespace()).collect();
    count(&text.replace(',', "."))
}

fn count(text: &str) -> Option<f64> {
    let split = |signs: &[char]| {
        let places = text.char_indices().skip(1).filter(|(index, letter)| {
            signs.contains(letter) && !text[..*index].ends_with(['+', '-', '*', '/', 'e'])
        });
        places.last()
    };
    let Some((index, sign)) = split(&['+', '-']).or_else(|| split(&['*', '/'])) else {
        return text.parse().ok().filter(|value: &f64| value.is_finite());
    };
    let (left, right) = (count(&text[..index])?, count(&text[index + 1..])?);
    let value = match sign {
        '+' => left + right,
        '-' => left - right,
        '*' => left * right,
        _ => left / right,
    };
    value.is_finite().then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_calculated_and_shown_short() {
        for (text, value) in [
            ("2+3*4", 14.0),
            ("-4,5", -4.5),
            ("10-2 - 3", 5.0),
            ("3*-2", -6.0),
            ("8/4/2", 1.0),
        ] {
            assert_eq!(calculate(text), Some(value), "{text}");
        }
        for text in ["", "1/0", "a+1", "inf"] {
            assert_eq!(calculate(text), None, "{text}");
        }
        let shown = [(1.5, 3), (-0.0, 3), (100.0, 0), (-0.2, 0)].map(|(value, digits)| tidy(value, digits));
        assert_eq!(shown, ["1.5", "0", "100", "0"]);
    }
}
