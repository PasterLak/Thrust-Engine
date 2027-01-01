#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MemoryKind {
    Ram,
    Vram,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MemoryRow {
    pub owner: &'static str,
    pub kind: MemoryKind,
    pub bytes: u64,
    pub peak: u64,
    pub limit: Option<u64>,
    pub grown: i64,
}

impl MemoryRow {
    pub fn is_over(&self) -> bool {
        self.limit.is_some_and(|limit| self.bytes > limit)
    }
}

#[derive(Clone, Default, Debug)]
pub struct MemoryReport {
    rows: Vec<MemoryRow>,
    told: Vec<u64>,
}

impl MemoryReport {
    pub fn begin(&mut self) {
        self.told.clear();
        self.told.extend(self.rows.iter().map(|row| row.bytes));
        self.rows.iter_mut().for_each(|row| row.bytes = 0);
    }

    pub fn add(&mut self, owner: &'static str, kind: MemoryKind, bytes: usize) {
        self.row(owner, kind).bytes += bytes as u64;
    }

    pub fn limit(&mut self, owner: &'static str, kind: MemoryKind, bytes: usize) {
        self.row(owner, kind).limit = Some(bytes as u64);
    }

    pub fn finish(&mut self) {
        for (index, row) in self.rows.iter_mut().enumerate() {
            row.peak = row.peak.max(row.bytes);
            let before = self.told.get(index).copied();
            row.grown = before.map_or(0, |before| row.bytes as i64 - before as i64);
        }
    }

    pub fn rows(&self) -> &[MemoryRow] {
        &self.rows
    }

    pub fn total(&self, kind: MemoryKind) -> u64 {
        let rows = self.rows.iter().filter(|row| row.kind == kind);
        rows.map(|row| row.bytes).sum()
    }

    fn row(&mut self, owner: &'static str, kind: MemoryKind) -> &mut MemoryRow {
        let known = self
            .rows
            .iter()
            .position(|row| row.owner == owner && row.kind == kind);
        let index = known.unwrap_or_else(|| {
            self.rows.push(MemoryRow {
                owner,
                kind,
                bytes: 0,
                peak: 0,
                limit: None,
                grown: 0,
            });
            self.rows.len() - 1
        });
        &mut self.rows[index]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn growth_peak_and_limit_belong_to_their_owner() {
        let mut report = MemoryReport::default();
        for (water, sky) in [(100, 50), (900, 50), (300, 50)] {
            report.begin();
            report.add("water", MemoryKind::Ram, water / 2);
            report.add("water", MemoryKind::Ram, water / 2);
            report.add("sky", MemoryKind::Vram, sky);
            report.limit("water", MemoryKind::Ram, 250);
            report.finish();
        }
        let [water, sky] = *report.rows() else {
            panic!("two owners");
        };
        assert_eq!((water.bytes, water.peak, water.grown), (300, 900, -600));
        assert!(water.is_over() && !sky.is_over());
        assert_eq!((sky.bytes, sky.peak, sky.grown), (50, 50, 0));
        assert_eq!(report.total(MemoryKind::Ram), 300);
        report.begin();
        report.finish();
        assert_eq!((report.rows()[1].bytes, report.rows()[1].grown), (0, -50));
    }
}
