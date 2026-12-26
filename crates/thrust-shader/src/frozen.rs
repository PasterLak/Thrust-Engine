use std::path::Path;
use std::process::Command;
use thrust_core::Fnv;

const HEADER: usize = 5;
const DECORATE: u32 = 71;
const SPEC_ID: u32 = 1;
const PASSES: &[&str] = &[
    "--target-env=vulkan1.3",
    "--scalar-block-layout",
    "--fold-spec-const-op-composite",
    "--ccp",
    "--eliminate-dead-branches",
    "--merge-return",
    "--eliminate-dead-functions",
    "--eliminate-dead-code-aggressive",
    "--cfg-cleanup",
    "--strip-debug",
];
const OPTIMIZER: &str = if cfg!(windows) {
    "spirv-opt.exe"
} else {
    "spirv-opt"
};

#[derive(Clone, Default)]
pub struct Frozen(Vec<(u32, u32)>);

impl Frozen {
    pub fn new(values: impl IntoIterator<Item = (u32, u32)>) -> Self {
        Self(values.into_iter().collect())
    }

    pub fn mark(&self) -> u64 {
        let words = self.0.iter().flat_map(|(id, value)| [*id, *value]);
        let bytes = words.flat_map(u32::to_le_bytes).collect::<Vec<_>>();
        PASSES
            .iter()
            .fold(Fnv::default().write(&bytes), |hash, pass| {
                hash.write(pass.as_bytes())
            })
            .finish()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn apply(&self, code: &[u32]) -> Vec<u32> {
        let mut frozen = code[..HEADER.min(code.len())].to_vec();
        let mut known = Vec::new();
        let mut at = frozen.len();
        while let Some(first) = code.get(at) {
            let (length, kind) = ((first >> 16) as usize, first & 0xffff);
            let Some(words) = code.get(at..at + length).filter(|words| !words.is_empty()) else {
                return code.to_vec();
            };
            at += length;
            if let [_, target, SPEC_ID, id] = words
                && kind == DECORATE
                && let Some((_, value)) = self.0.iter().find(|(known, _)| known == id)
            {
                known.push((*target, *value));
                continue;
            }
            let value = words.get(2).and_then(|own| {
                let found = known.iter().find(|(target, _)| target == own);
                found.map(|(_, value)| *value)
            });
            match (kind, value) {
                (48 | 49, Some(value)) => {
                    frozen.push(words[0] & !0xffff | if value == 0 { 42 } else { 41 });
                    frozen.extend(&words[1..]);
                }
                (50, Some(value)) => frozen.extend([words[0] & !0xffff | 43, words[1], words[2], value]),
                _ => frozen.extend(words),
            }
        }
        frozen
    }
}

pub(crate) fn cut(compiler: &Path, input: &Path, output: &Path) -> bool {
    let optimizer = compiler.with_file_name(OPTIMIZER);
    let result = Command::new(optimizer)
        .args(PASSES)
        .arg(input)
        .arg("-o")
        .arg(output)
        .output();
    result.is_ok_and(|result| result.status.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chosen_constants_become_fixed_and_others_stay_open() {
        let op = |kind: u32, rest: &[u32]| {
            let mut words = vec![(rest.len() as u32 + 1) << 16 | kind];
            words.extend(rest);
            words
        };
        let head = vec![0x0723_0203, 0x0001_0500, 0, 9, 0];
        let code = [
            head.clone(),
            op(DECORATE, &[4, SPEC_ID, 0]),
            op(DECORATE, &[5, SPEC_ID, 2]),
            op(DECORATE, &[6, SPEC_ID, 3]),
            op(48, &[1, 4]),
            op(49, &[1, 5]),
            op(50, &[2, 6, 7]),
        ]
        .concat();
        let expected = [
            head,
            op(DECORATE, &[5, SPEC_ID, 2]),
            op(42, &[1, 4]),
            op(49, &[1, 5]),
            op(43, &[2, 6, 99]),
        ]
        .concat();
        assert_eq!(Frozen::new([(0, 0), (3, 99)]).apply(&code), expected);
        assert_eq!(Frozen::default().apply(&code), code);
        let damaged = &code[..code.len() - 1];
        assert_eq!(Frozen::new([(0, 0)]).apply(damaged), damaged);
        assert_ne!(Frozen::new([(0, 0)]).mark(), Frozen::new([(0, 1)]).mark());
    }
}
