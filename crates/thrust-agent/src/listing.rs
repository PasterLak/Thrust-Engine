use serde_json::{Map, Value};

const DEFAULT_BYTES: usize = 1700;

pub(crate) struct Listing {
    rows: Vec<Value>,
    left: usize,
    room: usize,
    skipped: usize,
    cut_by: &'static str,
}

impl Listing {
    pub fn new(limit: usize, bytes: Option<u64>) -> Self {
        Self {
            rows: Vec::new(),
            left: limit,
            room: bytes.map_or(DEFAULT_BYTES, |bytes| bytes as usize),
            skipped: 0,
            cut_by: "limit",
        }
    }

    pub fn is_full(&self) -> bool {
        self.left == 0
    }

    pub fn skip(&mut self) {
        self.left = 0;
        self.skipped += 1;
    }

    pub fn push(&mut self, row: Value) -> bool {
        let bytes = row.to_string().len() + 1;
        if self.left == 0 || bytes > self.room && !self.rows.is_empty() {
            if self.left > 0 {
                self.cut_by = "bytes";
            }
            self.skip();
            return false;
        }
        self.left -= 1;
        self.room = self.room.saturating_sub(bytes);
        self.rows.push(row);
        true
    }

    pub fn finish(self, name: &str, answer: &mut Map<String, Value>) {
        if self.skipped > 0 {
            answer.insert("more".into(), self.skipped.into());
            answer.insert("cut_by".into(), self.cut_by.into());
        }
        answer.insert(name.into(), self.rows.into());
    }
}

pub(crate) fn rounded(value: f32) -> Value {
    ((f64::from(value) * 1000.0).round() / 1000.0).into()
}
