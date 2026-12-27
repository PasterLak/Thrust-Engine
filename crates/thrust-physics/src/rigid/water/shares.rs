use crate::rigid::cores::Crew;
use std::ops::{AddAssign, Range};
use thrust_core::math::Vec3;

pub const SHARES: usize = 16;
pub const LEAST: usize = 256;

#[derive(Clone, Copy)]
pub struct Pair {
    pub other: u32,
    pub slope: Vec3,
}

#[derive(Clone, Copy, Default)]
pub struct Sum {
    pub slope: Vec3,
    pub density: f32,
    pub square: f32,
}

#[derive(Clone)]
pub struct Share {
    pub from: usize,
    pub until: usize,
    pub beyond: usize,
    pub pairs: Vec<Pair>,
    pub ends: Vec<u32>,
    sums: Vec<Sum>,
    ways: Vec<Vec3>,
}

pub struct Parts<'a, S> {
    own: &'a mut [S],
    pairs: &'a mut [Pair],
    ends: &'a [u32],
    spill: &'a mut Vec<S>,
    from: usize,
    beyond: usize,
}

pub trait Spills: Copy + Default + AddAssign + Send + Sync {
    fn spill(share: &Share) -> &[Self];
    fn parts<'a>(share: &'a mut Share, own: &'a mut [Self]) -> Parts<'a, Self>;
}

impl AddAssign for Sum {
    fn add_assign(&mut self, other: Self) {
        self.slope += other.slope;
        self.density += other.density;
        self.square += other.square;
    }
}

impl Spills for Sum {
    fn spill(share: &Share) -> &[Self] {
        &share.sums
    }

    fn parts<'a>(share: &'a mut Share, own: &'a mut [Self]) -> Parts<'a, Self> {
        Parts {
            own,
            pairs: &mut share.pairs,
            ends: &share.ends,
            spill: &mut share.sums,
            from: share.from,
            beyond: share.beyond,
        }
    }
}

impl Spills for Vec3 {
    fn spill(share: &Share) -> &[Self] {
        &share.ways
    }

    fn parts<'a>(share: &'a mut Share, own: &'a mut [Self]) -> Parts<'a, Self> {
        Parts {
            own,
            pairs: &mut share.pairs,
            ends: &share.ends,
            spill: &mut share.ways,
            from: share.from,
            beyond: share.beyond,
        }
    }
}

impl Share {
    pub fn new(drops: usize, pairs: usize) -> Self {
        Self {
            from: 0,
            until: 0,
            beyond: 0,
            pairs: Vec::with_capacity(pairs),
            ends: Vec::with_capacity(drops + 1),
            sums: Vec::new(),
            ways: Vec::new(),
        }
    }

    pub fn takes(&mut self, range: Range<usize>) {
        (self.from, self.until) = (range.start, range.end);
    }
}

pub fn scatter<S: Spills>(
    crew: &Crew,
    shares: &mut [Share],
    sums: &mut Vec<S>,
    each: impl Fn(usize, &mut Pair) -> [S; 2] + Sync,
) {
    sums.clear();
    sums.resize(shares.last().map_or(0, |share| share.until), S::default());
    let mut tasks: [Option<Parts<'_, S>>; SHARES] = [const { None }; SHARES];
    let count = shares.len();
    let mut rest = &mut sums[..];
    for (task, share) in tasks.iter_mut().zip(&mut *shares) {
        let (own, after) = rest.split_at_mut(share.until - share.from);
        rest = after;
        *task = Some(S::parts(share, own));
    }
    crew.each(&mut tasks[..count], |task| {
        if let Some(parts) = task {
            parts.run(&each);
        }
    });
    for share in shares {
        for (sum, spilled) in sums[share.until..].iter_mut().zip(S::spill(share)) {
            *sum += *spilled;
        }
    }
}

impl<S: Spills> Parts<'_, S> {
    fn run(&mut self, each: &impl Fn(usize, &mut Pair) -> [S; 2]) {
        let count = self.own.len();
        self.spill.clear();
        self.spill
            .resize(self.beyond.saturating_sub(self.from + count), S::default());
        for index in 0..count {
            let mut whole = S::default();
            let [from, until] = [self.ends[index], self.ends[index + 1]].map(|end| end as usize);
            for pair in &mut self.pairs[from..until] {
                let [own, others] = each(self.from + index, pair);
                whole += own;
                let other = pair.other as usize - self.from;
                if other < count {
                    self.own[other] += others;
                } else {
                    self.spill[other - count] += others;
                }
            }
            self.own[index] += whole;
        }
    }
}
