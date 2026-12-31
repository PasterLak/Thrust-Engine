use thrust_core::QuickMap;

#[derive(Default)]
struct Kept<T> {
    value: T,
    frame: u32,
}

pub(crate) struct Table<T>(QuickMap<u64, Kept<T>>);

impl<T> Default for Table<T> {
    fn default() -> Self {
        Self(QuickMap::default())
    }
}

impl<T: Default> Table<T> {
    pub fn get(&mut self, id: u64, frame: u32) -> &mut T {
        let kept = self.0.entry(id).or_default();
        if frame.wrapping_sub(kept.frame) > 1 {
            kept.value = T::default();
        }
        kept.frame = frame;
        &mut kept.value
    }

    pub fn hold(&mut self, id: u64, frame: u32) -> &mut T {
        let kept = self.0.entry(id).or_default();
        kept.frame = frame;
        &mut kept.value
    }

    pub fn put(&mut self, id: u64, frame: u32, value: T) {
        self.0.insert(id, Kept { value, frame });
    }

    pub fn each(&self) -> impl Iterator<Item = (u64, &T)> {
        self.0.iter().map(|(id, kept)| (*id, &kept.value))
    }

    pub fn trim(&mut self, most: usize, frame: u32) {
        while self.0.len() > most {
            let age = |kept: &Kept<T>| frame.wrapping_sub(kept.frame);
            let oldest = self.0.iter().max_by_key(|(_, kept)| age(kept));
            let Some(oldest) = oldest.map(|(id, _)| *id) else {
                return;
            };
            self.0.remove(&oldest);
        }
    }

    pub fn known(&self, id: u64) -> bool {
        self.0.contains_key(&id)
    }

    pub fn sweep(&mut self, frame: u32) {
        self.0.retain(|_, kept| frame.wrapping_sub(kept.frame) <= 1);
    }
}
