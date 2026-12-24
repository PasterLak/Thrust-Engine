use super::*;
use thrust_core::Random;

const COMPUTE: Usage = Usage::Compute;

fn read(node: u16) -> Access {
    Access {
        node,
        usage: COMPUTE,
        writes: false,
    }
}

fn write(node: u16) -> Access {
    Access {
        writes: true,
        ..read(node)
    }
}

fn structure(transients: &[bool], passes: &[&[Access]]) -> Structure {
    let mut result = Structure::default();
    for pass in passes {
        result.accesses.extend_from_slice(pass);
        result.ends.push(result.accesses.len() as u32);
    }
    result.transients = transients
        .iter()
        .enumerate()
        .map(|(index, transient)| transient.then_some(index as u8))
        .collect();
    result
}

fn compile(transients: &[bool], passes: &[&[Access]]) -> Plan {
    Plan::compile(&structure(transients, passes)).unwrap()
}

#[test]
fn passes_without_a_shared_resource_overlap() {
    let plan = compile(
        &[false; 3],
        &[&[write(0)], &[write(1)], &[read(0), read(1), write(2)]],
    );
    assert_eq!(plan.levels.len(), 2);
    assert_eq!(plan.levels[0].steps, 0..2);
    assert!(plan.levels[0].before.is_empty());
    assert_eq!(plan.levels[1].before, UsageSet::of(COMPUTE));
}

#[test]
fn readers_share_a_level_and_a_writer_waits_for_them() {
    let plan = compile(
        &[false; 3],
        &[
            &[write(0)],
            &[read(0), write(1)],
            &[read(0), write(2)],
            &[write(0)],
        ],
    );
    let steps: Vec<_> = plan.levels.iter().map(|level| level.steps.clone()).collect();
    assert_eq!(steps, [0..1, 1..3, 3..4]);
}

#[test]
fn a_pass_nobody_needs_is_removed_with_its_inputs() {
    let plan = compile(
        &[true, true, false],
        &[&[write(0)], &[read(0), write(1)], &[write(2)]],
    );
    assert_eq!(plan.steps, [2]);
    assert!(plan.spans.is_empty());
}

#[test]
fn a_transient_read_before_any_write_names_the_pass() {
    let broken = structure(&[true, false], &[&[write(1)], &[read(0), write(1)]]);
    assert_eq!(Plan::compile(&broken).unwrap_err(), 1);
}

#[test]
fn transients_are_discarded_once_and_live_between_first_and_last_use() {
    let plan = compile(
        &[true, false, true],
        &[
            &[write(0)],
            &[read(0), write(1)],
            &[read(1), write(2)],
            &[read(2), write(1)],
        ],
    );
    assert_eq!(plan.fresh, [0, 2]);
    let spans: Vec<_> = plan.spans.iter().map(|span| (span.first, span.last)).collect();
    assert_eq!(spans, [(0, 1), (2, 3)]);
}

#[test]
fn a_barrier_names_only_the_stages_that_wait() {
    let build = Access {
        usage: Usage::Build,
        ..read(0)
    };
    let plan = compile(&[false; 2], &[&[write(0)], &[build, write(1)]]);
    let level = &plan.levels[1];
    assert_eq!(level.before, UsageSet::of(COMPUTE));
    assert_eq!(level.after, UsageSet::of(Usage::Build));
}

fn conflicts(a: &[Access], b: &[Access]) -> bool {
    a.iter()
        .any(|a| b.iter().any(|b| a.node == b.node && (a.writes || b.writes)))
}

#[test]
fn random_graphs_keep_the_declared_order_and_guard_every_conflict() {
    let mut random = Random::new(5);
    for _ in 0..300 {
        let mut pick = |limit: usize| (random.next_u64() % limit as u64) as usize;
        let mut declared = Structure {
            transients: vec![None; 8],
            ..Structure::default()
        };
        for _ in 0..24 {
            for _ in 0..1 + pick(4) {
                declared.accesses.push(Access {
                    node: pick(8) as u16,
                    usage: [Usage::Compute, Usage::Build, Usage::Transfer][pick(3)],
                    writes: pick(3) == 0,
                });
            }
            declared.accesses.push(Access {
                writes: true,
                ..read(pick(8) as u16)
            });
            declared.ends.push(declared.accesses.len() as u32);
        }
        let plan = Plan::compile(&declared).unwrap();
        let level_of = |pass: u16| {
            let step = plan.steps.iter().position(|step| *step == pass).unwrap() as u32;
            plan.levels
                .iter()
                .position(|level| level.steps.contains(&step))
                .unwrap()
        };
        for later in 0..24u16 {
            for earlier in 0..later {
                let (a, b) = (
                    declared.accesses_of(earlier as usize),
                    declared.accesses_of(later as usize),
                );
                if !conflicts(a, b) {
                    continue;
                }
                let (from, to) = (level_of(earlier), level_of(later));
                assert!(from < to);
                for a in a {
                    for b in b.iter().filter(|b| a.node == b.node && (a.writes || b.writes)) {
                        let mut reached = UsageSet::of(a.usage);
                        for level in &plan.levels[from + 1..=to] {
                            if !level.before.is_empty()
                                && level
                                    .before
                                    .iter()
                                    .any(|usage| reached.holds(UsageSet::of(usage)))
                            {
                                reached = reached.with(level.after);
                            }
                        }
                        assert!(reached.holds(UsageSet::of(b.usage)), "{a:?} {b:?}");
                    }
                }
            }
        }
    }
}
