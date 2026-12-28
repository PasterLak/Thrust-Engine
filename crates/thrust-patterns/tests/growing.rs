use std::collections::HashSet;
use thrust_patterns::{Limits, Options, Pattern, Sheet};

const ROOMS: &str = "
################
#....#.........#
#....#.........#
#....+....######
#....#....#....#
######....+....#
#....#....#....#
#....+....#....#
#....#....######
#....#.........#
################";

fn cells(text: &str) -> (usize, Vec<u16>) {
    let lines: Vec<_> = text.trim().lines().collect();
    (lines[0].len(), lines.concat().bytes().map(u16::from).collect())
}

fn sheet((width, cells): &(usize, Vec<u16>)) -> Sheet<'_> {
    Sheet {
        width: *width,
        height: cells.len() / width,
        cells,
    }
}

fn squares(cells: &[u16], width: usize, side: usize) -> HashSet<Vec<u16>> {
    let height = cells.len() / width;
    let mut all = HashSet::new();
    for y in 0..=height - side {
        for x in 0..=width - side {
            let at = |index: usize| cells[(y + index / side) * width + x + index % side];
            all.insert((0..side * side).map(at).collect());
        }
    }
    all
}

#[test]
fn every_place_of_a_new_map_is_known_from_the_sample() {
    let rooms = cells(ROOMS);
    for side in [2, 3] {
        let options = Options {
            side,
            ..Options::default()
        };
        let pattern = Pattern::learn(&[sheet(&rooms)], options, Limits::default()).unwrap();
        let known = squares(&rooms.1, rooms.0, side);
        for seed in 0..20 {
            let map = pattern.grow(40, 24, seed, &[]).unwrap();
            assert!(
                squares(&map, 40, side).is_subset(&known),
                "side {side} seed {seed}"
            );
            assert!(
                map[..40].iter().all(|cell| *cell == u16::from(b'#')),
                "the wall goes round"
            );
            assert_eq!(map, pattern.grow(40, 24, seed, &[]).unwrap());
        }
        assert_ne!(
            pattern.grow(40, 24, 1, &[]).unwrap(),
            pattern.grow(40, 24, 2, &[]).unwrap()
        );
    }
}

#[test]
fn fixed_cells_stay_and_impossible_ones_are_refused() {
    let rooms = cells(ROOMS);
    let pattern = Pattern::learn(&[sheet(&rooms)], Options::default(), Limits::default()).unwrap();
    let mut fixed = vec![None; 30 * 20];
    fixed[5 * 30 + 7] = Some(u16::from(b'+'));
    fixed[12 * 30 + 20] = Some(u16::from(b'.'));
    for seed in 0..10 {
        let map = pattern.grow(30, 20, seed, &fixed).unwrap();
        assert_eq!([map[5 * 30 + 7], map[12 * 30 + 20]], (*b"+.").map(u16::from));
    }
    fixed[0] = Some(u16::from(b'.'));
    assert_eq!(pattern.grow(30, 20, 1, &fixed).unwrap_err().code, "patterns.none");
}

#[test]
fn turns_and_mirrors_add_places() {
    let sample = cells("ab\ncd");
    let count = |mirrored, turned| {
        let options = Options {
            side: 2,
            edges: false,
            mirrored,
            turned,
        };
        Pattern::learn(&[sheet(&sample)], options, Limits::default())
            .unwrap()
            .kinds()
    };
    assert_eq!(
        [
            count(false, false),
            count(true, false),
            count(false, true),
            count(true, true)
        ],
        [1, 2, 4, 8]
    );
}

#[test]
fn a_hard_sample_is_solved_by_going_back() {
    let sample = cells("abcabc\nbcabca\ncabcab\nabcabc");
    let options = Options {
        side: 2,
        edges: false,
        ..Options::default()
    };
    let pattern = Pattern::learn(&[sheet(&sample)], options, Limits::default()).unwrap();
    let mut fixed = vec![None; 32 * 32];
    fixed[32 * 32 - 1] = Some(u16::from(b'c'));
    for seed in 0..5 {
        let map = pattern.grow(32, 32, seed, &fixed).unwrap();
        assert_eq!(map[0], u16::from(b'a'));
    }
}

#[test]
fn wrong_sizes_are_told() {
    let rooms = cells(ROOMS);
    let learn = |options, limits| Pattern::learn(&[sheet(&rooms)], options, limits);
    let side = |side| Options {
        side,
        ..Options::default()
    };
    assert!(learn(side(1), Limits::default()).is_err());
    assert!(learn(side(4), Limits::default()).is_err());
    assert!(Pattern::learn(&[], side(2), Limits::default()).is_err());
    let few = Limits {
        kinds: 3,
        ..Limits::default()
    };
    assert_eq!(learn(side(2), few).unwrap_err().code, "patterns.limit");
    let short = Limits {
        work: 10,
        ..Limits::default()
    };
    assert_eq!(
        learn(side(2), short)
            .unwrap()
            .grow(20, 20, 1, &[])
            .unwrap_err()
            .code,
        "patterns.limit"
    );
    let pattern = learn(side(2), Limits::default()).unwrap();
    assert!(pattern.grow(0, 5, 1, &[]).is_err());
    assert!(pattern.grow(5, 5, 1, &[None]).is_err());
    assert!(pattern.grow(usize::MAX, 5, 1, &[]).is_err());
}
