use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::{Builder, JoinHandle};
use thrust_asset::PagedTexture;
use thrust_core::{Error, Result};

const WORKERS: usize = 3;

type Asked = (Arc<PagedTexture>, u32, u32);
type Read = Result<(u32, Vec<u8>)>;

pub(super) struct Workers {
    requests: Option<Sender<Asked>>,
    loaded: Receiver<Read>,
    threads: Vec<JoinHandle<()>>,
}

impl Workers {
    pub fn new() -> Result<Self> {
        let (requests, queue) = channel::<Asked>();
        let (results, loaded) = channel();
        let queue = Arc::new(Mutex::new(queue));
        let mut threads = Vec::with_capacity(WORKERS);
        for _ in 0..WORKERS {
            let (queue, results) = (queue.clone(), results.clone());
            let next = move || queue.lock().ok().and_then(|queue| queue.recv().ok());
            let work = move || {
                while let Some((texture, page, entry)) = next() {
                    let read = texture.read(page).map(|bytes| (entry, bytes));
                    if results.send(read).is_err() {
                        return;
                    }
                }
            };
            let thread = Builder::new().name("texture pages".into()).spawn(work);
            threads.push(thread.map_err(Error::wrap("render.pages", "worker"))?);
        }
        Ok(Self {
            requests: Some(requests),
            loaded,
            threads,
        })
    }

    pub fn ask(&self, texture: &Arc<PagedTexture>, page: u32, entry: u32) -> Result<()> {
        let queue = self.requests.as_ref();
        let sent = queue.is_some_and(|queue| queue.send((texture.clone(), page, entry)).is_ok());
        sent.then_some(())
            .ok_or_else(|| Error::new("render.pages", "the page workers stopped"))
    }

    pub fn take(&self) -> Option<Read> {
        self.loaded.try_recv().ok()
    }
}

impl Drop for Workers {
    fn drop(&mut self) {
        self.requests = None;
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}
