use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

const INTERVAL: Duration = Duration::from_millis(100);

type Stamp = (SystemTime, u64);

pub(crate) struct Watch {
    pub path: PathBuf,
    loaded: Option<Stamp>,
    seen: Option<Stamp>,
    next: Instant,
}

impl Watch {
    pub fn new(path: PathBuf) -> Self {
        let mut watch = Self {
            path,
            loaded: None,
            seen: None,
            next: Instant::now(),
        };
        watch.loaded = watch.stamp();
        watch
    }

    fn stamp(&self) -> Option<Stamp> {
        let data = fs::metadata(&self.path).ok()?;
        Some((data.modified().ok()?, data.len()))
    }

    pub fn changed(&mut self) -> bool {
        let now = Instant::now();
        if now < self.next {
            return false;
        }
        self.next = now + INTERVAL;
        let stamp = self.stamp();
        let settled = stamp == self.seen;
        self.seen = stamp;
        if stamp.is_none() || stamp == self.loaded || !settled {
            return false;
        }
        self.loaded = stamp;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_counts_once_and_only_when_it_settled() {
        let path = std::env::temp_dir().join(format!("thrust-reload-watch-{}", std::process::id()));
        fs::write(&path, "one").unwrap();
        let mut watch = Watch::new(path.clone());
        let mut check = || {
            watch.next = Instant::now();
            watch.changed()
        };
        assert!(!check() && !check());
        fs::write(&path, "longer").unwrap();
        assert!(!check());
        fs::write(&path, "longer still").unwrap();
        assert!(!check());
        assert!(check());
        assert!(!check());
        fs::remove_file(&path).unwrap();
        assert!(!check() && !check());
    }
}
