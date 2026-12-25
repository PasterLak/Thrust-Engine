use super::{Viseme, Visemes};
use crate::Pose;

type Rule = (Viseme, &'static [(&'static str, f32)]);

const PARTS: [Rule; 7] = [
    (
        Viseme::Open,
        &[
            ("jawopen", 0.65),
            ("mouthlowerdown", 0.25),
            ("mouthupperup", 0.15),
        ],
    ),
    (
        Viseme::Middle,
        &[
            ("jawopen", 0.35),
            ("mouthstretch", 0.3),
            ("mouthlowerdown", 0.2),
            ("mouthsmile", 0.1),
        ],
    ),
    (
        Viseme::Wide,
        &[("jawopen", 0.15), ("mouthstretch", 0.4), ("mouthsmile", 0.3)],
    ),
    (Viseme::Round, &[("jawopen", 0.4), ("mouthfunnel", 0.6)]),
    (
        Viseme::Narrow,
        &[("jawopen", 0.12), ("mouthpucker", 0.75), ("mouthfunnel", 0.2)],
    ),
    (Viseme::Closed, &[("mouthpress", 0.4), ("mouthroll", 0.25)]),
    (
        Viseme::Hiss,
        &[
            ("jawopen", 0.06),
            ("mouthstretch", 0.3),
            ("mouthlowerdown", 0.3),
            ("mouthupperup", 0.15),
        ],
    ),
];
const WHOLE: [(Viseme, &[&str]); 7] = [
    (Viseme::Open, &["visemeaa", "aa", "a", "vrca"]),
    (Viseme::Middle, &["visemee", "ee", "e", "vrce"]),
    (Viseme::Wide, &["visemei", "ih", "i", "vrci"]),
    (Viseme::Round, &["visemeo", "oh", "o", "vrco"]),
    (Viseme::Narrow, &["visemeu", "ou", "u", "vrcu"]),
    (Viseme::Closed, &["visemepp"]),
    (Viseme::Hiss, &["visemess"]),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Mouth {
    rules: Vec<(Viseme, usize, f32)>,
}

pub(super) fn plain(name: &str) -> String {
    let last = name.rsplit(['.', ':']).next().unwrap_or(name);
    let letters = last.chars().filter(|letter| letter.is_ascii_alphanumeric());
    letters.map(|letter| letter.to_ascii_lowercase()).collect()
}

fn of_side<'a>(name: &'a str, part: &str) -> Option<&'a str> {
    let rest = name.strip_prefix(part)?;
    ["", "left", "right", "l", "r", "lower", "upper"]
        .contains(&rest)
        .then_some(rest)
}

impl Mouth {
    pub fn new<T: AsRef<str>>(names: &[T]) -> Option<Self> {
        let names: Vec<String> = names.iter().map(|name| plain(name.as_ref())).collect();
        let mut rules = Vec::new();
        for (viseme, ways) in WHOLE {
            let found = names.iter().position(|name| ways.contains(&name.as_str()));
            rules.extend(found.map(|morph| (viseme, morph, 1.0)));
        }
        if rules.len() < 3 {
            rules.clear();
            for (viseme, parts) in PARTS {
                for (part, weight) in parts {
                    let morphs = names.iter().enumerate();
                    let morphs = morphs.filter(|(_, name)| of_side(name, part).is_some());
                    rules.extend(morphs.map(|(morph, _)| (viseme, morph, *weight)));
                }
            }
        }
        let opens = rules.iter().any(|(viseme, _, _)| *viseme == Viseme::Open);
        opens.then_some(Self { rules })
    }

    pub fn from_rules(rules: Vec<(Viseme, usize, f32)>) -> Self {
        Self { rules }
    }

    pub fn speak(&self, pose: &mut Pose, visemes: &Visemes, amount: f32) {
        for (viseme, morph, weight) in &self.rules {
            if let Some(target) = pose.morphs.get_mut(*morph) {
                *target = (*target + visemes[*viseme as usize] * weight * amount).min(1.0);
            }
        }
    }
}
