use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) struct Rows {
    start: usize,
    end: usize,
}

impl Rows {
    pub fn first(count: usize) -> Self {
        Self { start: 0, end: count }
    }

    pub fn widen(&mut self, rows: Range<usize>) {
        if self.start >= self.end {
            (self.start, self.end) = (rows.start, rows.end);
        } else if !rows.is_empty() {
            self.start = self.start.min(rows.start);
            self.end = self.end.max(rows.end);
        }
    }

    pub fn take(&mut self) -> Range<usize> {
        let rows = std::mem::take(self);
        rows.start..rows.end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_grow_until_they_are_taken() {
        let mut rows = Rows::default();
        rows.widen(4..6);
        rows.widen(9..10);
        rows.widen(3..3);
        assert_eq!(rows.take(), 4..10);
        assert!(rows.take().is_empty());
        assert_eq!(Rows::first(3).take(), 0..3);
    }
}
