use crate::plural::{Rule, marks};
use std::collections::HashMap;
use thrust_core::{Error, Result};

const MOST_DECIMALS: u8 = 6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value<'a> {
    Text(&'a str),
    Count(u64),
    Number(f64, u8),
}

#[derive(Clone, Debug, PartialEq)]
enum Piece {
    Text(String),
    Slot(String),
}

struct Phrase {
    forms: Vec<Vec<Piece>>,
    rule: Rule,
    marks: [char; 2],
}

pub struct Phrases {
    language: String,
    names: Vec<&'static str>,
    phrases: Vec<Option<Phrase>>,
    spare: Vec<Option<Phrase>>,
}

fn broken(line: usize, reason: &str) -> Error {
    Error::new("text.phrases", format!("line {line}: {reason}"))
}

fn pieces(text: &str) -> Option<Vec<Piece>> {
    let (mut pieces, mut plain) = (Vec::new(), String::new());
    let mut letters = text.chars();
    while let Some(letter) = letters.next() {
        match letter {
            '\\' => plain.push(match letters.next()? {
                'n' => '\n',
                other => other,
            }),
            '{' => {
                if !plain.is_empty() {
                    pieces.push(Piece::Text(std::mem::take(&mut plain)));
                }
                let (name, rest) = letters.as_str().split_once('}')?;
                if name.is_empty() || name.contains('{') {
                    return None;
                }
                pieces.push(Piece::Slot(name.to_owned()));
                letters = rest.chars();
            }
            '}' => return None,
            other => plain.push(other),
        }
    }
    if !plain.is_empty() {
        pieces.push(Piece::Text(plain));
    }
    Some(pieces)
}

fn split(text: &str) -> Vec<&str> {
    let (mut parts, mut start, mut escaped) = (Vec::new(), 0, false);
    for (place, letter) in text.char_indices() {
        if letter == '|' && !escaped {
            parts.push(text[start..place].trim());
            start = place + 1;
        }
        escaped = letter == '\\' && !escaped;
    }
    parts.push(text[start..].trim());
    parts
}

fn read(language: &str, text: &str, names: &[&'static str]) -> Result<Vec<Option<Phrase>>> {
    let places: HashMap<_, _> = names
        .iter()
        .enumerate()
        .map(|(place, name)| (*name, place))
        .collect();
    let mut phrases: Vec<_> = std::iter::repeat_with(|| None).take(names.len()).collect();
    let rule = Rule::of(language);
    for (index, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts = line.split_once('=');
        let (name, words) = parts.ok_or_else(|| broken(index + 1, "no = in it"))?;
        let Some(place) = places.get(name.trim()) else {
            continue;
        };
        let forms = split(words).into_iter().map(pieces).collect::<Option<Vec<_>>>();
        let forms = forms.ok_or_else(|| broken(index + 1, "a bracket or backslash is left open"))?;
        if forms.len() > 1 && forms.len() != rule.forms().len() {
            let wanted = rule.forms();
            return Err(broken(index + 1, &format!("needs the forms {wanted:?}")));
        }
        let counts = |piece: &Piece| matches!(piece, Piece::Slot(_));
        if forms.len() > 1 && !forms.iter().flatten().any(counts) {
            return Err(broken(index + 1, "forms without a number"));
        }
        phrases[*place] = Some(Phrase {
            forms,
            rule,
            marks: marks(language),
        });
    }
    Ok(phrases)
}

fn whole(out: &mut String, number: u64, group: char) {
    let mut digits = [0; 20];
    let (mut rest, mut count) = (number, 0);
    loop {
        digits[count] = (rest % 10) as u8;
        (rest, count) = (rest / 10, count + 1);
        if rest == 0 {
            break;
        }
    }
    for place in (0..count).rev() {
        out.push(char::from(b'0' + digits[place]));
        if place > 0 && place % 3 == 0 && number >= 10_000 {
            out.push(group);
        }
    }
}

impl Value<'_> {
    fn write(self, out: &mut String, [group, point]: [char; 2]) {
        match self {
            Value::Text(text) => out.push_str(text),
            Value::Count(count) => whole(out, count, group),
            Value::Number(number, decimals) => {
                let decimals = decimals.min(MOST_DECIMALS);
                let scale = 10_u64.pow(u32::from(decimals));
                let all = (number.abs() * scale as f64).round() as u64;
                if number < 0.0 && all > 0 {
                    out.push('-');
                }
                whole(out, all / scale, group);
                if decimals > 0 {
                    out.push(point);
                    for place in (0..u32::from(decimals)).rev() {
                        out.push(char::from(b'0' + (all / 10_u64.pow(place) % 10) as u8));
                    }
                }
            }
        }
    }
}

impl Phrases {
    pub fn new(names: &[&'static str], language: &str, text: &str) -> Result<Self> {
        Ok(Self {
            language: language.into(),
            names: names.to_vec(),
            spare: read(language, text, names)?,
            phrases: Vec::new(),
        })
    }

    pub fn change(&mut self, language: &str, text: &str) -> Result<()> {
        self.phrases = read(language, text, &self.names)?;
        self.language = language.into();
        Ok(())
    }

    pub fn language(&self) -> &str {
        &self.language
    }

    pub fn missing(&self) -> impl Iterator<Item = &'static str> {
        let known = if self.phrases.is_empty() {
            &self.spare
        } else {
            &self.phrases
        };
        let holes = self
            .names
            .iter()
            .zip(known)
            .filter(|(_, phrase)| phrase.is_none());
        holes.map(|(name, _)| *name)
    }

    pub fn write(&self, out: &mut String, phrase: usize, values: &[(&str, Value<'_>)]) {
        let own = self.phrases.get(phrase).and_then(Option::as_ref);
        let Some(found) = own.or_else(|| self.spare.get(phrase)?.as_ref()) else {
            out.push_str(self.names.get(phrase).unwrap_or(&"?"));
            return;
        };
        let value = |name: &str| {
            values
                .iter()
                .find(|(own, _)| *own == name)
                .map(|(_, value)| *value)
        };
        let count = found.forms.iter().flatten().find_map(|piece| match piece {
            Piece::Slot(name) => value(name).and_then(|value| match value {
                Value::Count(count) => Some(count),
                _ => None,
            }),
            Piece::Text(_) => None,
        });
        let form = count.map(|count| found.rule.choose(count));
        let place = form.and_then(|form| found.rule.forms().iter().position(|own| *own == form));
        let last = found.forms.len() - 1;
        for piece in &found.forms[place.unwrap_or(last).min(last)] {
            match piece {
                Piece::Text(text) => out.push_str(text),
                Piece::Slot(name) => match value(name) {
                    Some(value) => value.write(out, found.marks),
                    None => out.extend(["{", name, "}"]),
                },
            }
        }
    }

    pub fn get(&self, phrase: usize, values: &[(&str, Value<'_>)]) -> String {
        let mut out = String::new();
        self.write(&mut out, phrase, values);
        out
    }

    pub fn choose<'a>(wanted: &[String], offered: &[&'a str]) -> Option<&'a str> {
        let base = |language: &str| {
            language
                .split(['-', '_'])
                .next()
                .unwrap_or_default()
                .to_lowercase()
        };
        let same = |a: &str, b: &str| a.replace('_', "-").eq_ignore_ascii_case(&b.replace('_', "-"));
        wanted
            .iter()
            .find_map(|wanted| {
                let whole = offered.iter().find(|own| same(own, wanted));
                whole.or_else(|| offered.iter().find(|own| base(own) == base(wanted)))
            })
            .copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: [&str; 5] = ["greeting", "apples", "price", "quit", "two"];
    const ENGLISH: &str = "# menu\ngreeting = Hello, {name}!\napples = {count} apple | {count} apples\n\
        price = {sum} for \\{all\\} \\| each\nquit = Quit\ntwo = one\\ntwo";
    const RUSSIAN: &str = "apples = {count} яблоко | {count} яблока | {count} яблок\n\
        price = Цена {sum}\ngreeting=Привет, {name}!\nold = лишнее";

    #[test]
    fn phrases_take_values_and_forms() -> Result<()> {
        let mut phrases = Phrases::new(&NAMES, "en", ENGLISH)?;
        let apples = |phrases: &Phrases, count| phrases.get(1, &[("count", Value::Count(count))]);
        assert_eq!(phrases.get(0, &[("name", Value::Text("Ada"))]), "Hello, Ada!");
        assert_eq!(
            [apples(&phrases, 1), apples(&phrases, 12_345)],
            ["1 apple", "12,345 apples"]
        );
        let sum = [("sum", Value::Number(-1234567.891, 2))];
        assert_eq!(phrases.get(2, &sum), "-1,234,567.89 for {all} | each");
        assert_eq!(phrases.get(4, &[]), "one\ntwo");
        phrases.change("ru", RUSSIAN)?;
        let some = [1, 3, 11, 25, 1_000_000].map(|count| apples(&phrases, count));
        assert_eq!(
            some,
            [
                "1 яблоко",
                "3 яблока",
                "11 яблок",
                "25 яблок",
                "1\u{a0}000\u{a0}000 яблок"
            ]
        );
        assert_eq!(phrases.get(2, &sum), "Цена -1\u{a0}234\u{a0}567,89");
        assert_eq!(phrases.get(3, &[]), "Quit");
        assert_eq!(phrases.missing().collect::<Vec<_>>(), ["quit", "two"]);
        assert_eq!(phrases.get(0, &[]), "Привет, {name}!");
        assert_eq!(phrases.get(99, &[]), "?");
        Ok(())
    }

    #[test]
    fn mistakes_are_named_with_their_line() {
        for (text, line) in [
            ("quit = a\napples = {count} яблоко | {count} яблок", "line 2"),
            ("quit", "line 1"),
            ("quit = {", "line 1"),
            ("quit = }", "line 1"),
            ("quit = bye {name", "line 1"),
            ("quit = {a{b}", "line 1"),
            ("quit = a | b | c", "line 1"),
        ] {
            let error = Phrases::new(&NAMES, "ru", text)
                .err()
                .map(|error| error.to_string());
            assert!(
                error.as_ref().is_some_and(|error| error.contains(line)),
                "{text} {error:?}"
            );
        }
    }

    #[test]
    fn the_language_of_the_player_is_found() {
        let offered = ["en", "de", "pt-BR", "zh-Hans"];
        let choose = |wanted: &[&str]| {
            let wanted: Vec<_> = wanted.iter().map(|language| (*language).to_owned()).collect();
            Phrases::choose(&wanted, &offered)
        };
        assert_eq!(choose(&["fi-FI", "de_AT", "en-GB"]), Some("de"));
        assert_eq!(choose(&["pt-PT"]), Some("pt-BR"));
        assert_eq!(choose(&["pt_br"]), Some("pt-BR"));
        assert_eq!(choose(&["fi"]), None);
    }

    #[test]
    fn damaged_phrases_do_no_harm() {
        thrust_counting::harm_text(RUSSIAN, 20_000, 1 << 24, |text| {
            if let Ok(phrases) = Phrases::new(&NAMES, "ru", text) {
                phrases.get(1, &[("count", Value::Count(5))]);
            }
        });
    }
}
