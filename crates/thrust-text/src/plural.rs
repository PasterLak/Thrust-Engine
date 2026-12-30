#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plural {
    Zero,
    One,
    Two,
    Few,
    Many,
    Other,
}

use Plural::{Few, Many, One, Other, Two, Zero};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Rule {
    None,
    English,
    French,
    EastSlavic,
    Polish,
    Czech,
    SouthSlavic,
    Arabic,
    Hebrew,
    Romanian,
    Lithuanian,
    Latvian,
    Slovenian,
}

impl Rule {
    pub fn of(language: &str) -> Self {
        match language.split(['-', '_']).next().unwrap_or_default() {
            "ja" | "zh" | "ko" | "vi" | "th" | "id" | "ms" => Self::None,
            "fr" | "pt" | "hy" | "hi" | "bn" | "fa" => Self::French,
            "ru" | "uk" | "be" => Self::EastSlavic,
            "pl" => Self::Polish,
            "cs" | "sk" => Self::Czech,
            "sr" | "hr" | "bs" => Self::SouthSlavic,
            "ar" => Self::Arabic,
            "he" => Self::Hebrew,
            "ro" => Self::Romanian,
            "lt" => Self::Lithuanian,
            "lv" => Self::Latvian,
            "sl" => Self::Slovenian,
            _ => Self::English,
        }
    }

    pub fn forms(self) -> &'static [Plural] {
        match self {
            Self::None => &[Other],
            Self::English | Self::French => &[One, Other],
            Self::EastSlavic | Self::Polish => &[One, Few, Many],
            Self::Czech | Self::SouthSlavic | Self::Romanian | Self::Lithuanian => &[One, Few, Other],
            Self::Arabic => &[Zero, One, Two, Few, Many, Other],
            Self::Hebrew => &[One, Two, Other],
            Self::Latvian => &[Zero, One, Other],
            Self::Slovenian => &[One, Two, Few, Other],
        }
    }

    pub fn choose(self, count: u64) -> Plural {
        let (ten, hundred) = (count % 10, count % 100);
        let teen = (11..=19).contains(&hundred);
        let slavic_few = (2..=4).contains(&ten) && !(12..=14).contains(&hundred);
        match self {
            Self::None => Other,
            Self::English if count == 1 => One,
            Self::French if count <= 1 => One,
            Self::EastSlavic | Self::SouthSlavic if ten == 1 && hundred != 11 => One,
            Self::Polish | Self::Czech | Self::Romanian if count == 1 => One,
            Self::EastSlavic | Self::Polish | Self::SouthSlavic if slavic_few => Few,
            Self::EastSlavic | Self::Polish => Many,
            Self::Czech if (2..=4).contains(&count) => Few,
            Self::Arabic => match (count, hundred) {
                (0, _) => Zero,
                (1, _) => One,
                (2, _) => Two,
                (_, 3..=10) => Few,
                (_, 11..) => Many,
                _ => Other,
            },
            Self::Hebrew if count == 1 => One,
            Self::Hebrew if count == 2 => Two,
            Self::Romanian if count == 0 || (1..=19).contains(&hundred) => Few,
            Self::Lithuanian if ten == 1 && !teen => One,
            Self::Lithuanian if ten >= 2 && !teen => Few,
            Self::Latvian if ten == 0 || teen => Zero,
            Self::Latvian if ten == 1 => One,
            Self::Slovenian => match hundred {
                1 => One,
                2 => Two,
                3 | 4 => Few,
                _ => Other,
            },
            _ => Other,
        }
    }
}

pub fn forms(language: &str) -> &'static [Plural] {
    Rule::of(language).forms()
}

pub fn form(language: &str, count: u64) -> usize {
    let (rule, own) = (Rule::of(language), Rule::of(language).choose(count));
    let place = rule.forms().iter().position(|form| *form == own);
    place.unwrap_or(rule.forms().len() - 1)
}

pub(crate) fn marks(language: &str) -> [char; 2] {
    match language.split(['-', '_']).next().unwrap_or_default() {
        "de" | "es" | "it" | "nl" | "pt" | "id" | "tr" | "da" | "el" | "sr" | "hr" | "sl" | "ro" | "vi" => {
            ['.', ',']
        }
        "ru" | "uk" | "be" | "fr" | "pl" | "cs" | "sk" | "sv" | "nb" | "no" | "fi" | "hu" | "bg" | "lt"
        | "lv" | "et" => ['\u{a0}', ','],
        _ => [',', '.'],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_form_has_a_place_in_its_language() {
        assert_eq!([1, 3, 5].map(|count| form("ru", count)), [0, 1, 2]);
        assert_eq!([1, 3].map(|count| form("de", count)), [0, 1]);
        assert_eq!(form("ja", 1), 0);
        assert_eq!(forms("ru").len(), 3);
    }

    #[test]
    fn numbers_choose_their_form() {
        let row = |language: &str| {
            let rule = Rule::of(language);
            [0, 1, 2, 5, 11, 12, 21, 22, 101, 111, 112, 1000].map(|count| rule.choose(count))
        };
        assert_eq!(
            row("en-US"),
            [
                Other, One, Other, Other, Other, Other, Other, Other, Other, Other, Other, Other
            ]
        );
        assert_eq!(
            row("ru"),
            [Many, One, Few, Many, Many, Many, One, Few, One, Many, Many, Many]
        );
        assert_eq!(
            row("pl_PL"),
            [
                Many, One, Few, Many, Many, Many, Many, Few, Many, Many, Many, Many
            ]
        );
        assert_eq!(
            row("ar"),
            [
                Zero, One, Two, Few, Many, Many, Many, Many, Other, Many, Many, Other
            ]
        );
        assert_eq!(Rule::of("fr").choose(0), One);
        assert_eq!(Rule::of("ja").choose(1), Other);
    }

    #[test]
    fn every_chosen_form_is_one_the_language_has() {
        for language in [
            "ja", "en", "fr", "ru", "pl", "cs", "sr", "ar", "he", "ro", "lt", "lv", "sl",
        ] {
            let rule = Rule::of(language);
            let mut seen: Vec<_> = (0..1000).map(|count| rule.choose(count)).collect();
            seen.sort_by_key(|form| *form as u8);
            seen.dedup();
            assert_eq!(seen, rule.forms(), "{language}");
        }
    }
}
