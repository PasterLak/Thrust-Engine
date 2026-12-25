mod band;
mod reel;

pub use band::Band;

use crate::Track;
use band::{Deck, Order};
use reel::{Reel, Worker};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, SyncSender, channel, sync_channel};
use thrust_core::{Error, Result};

pub const MOST_LAYERS: usize = 8;
const ORDERS: usize = 8;

#[derive(Clone)]
pub struct Song {
    pub layers: Vec<Track>,
    pub looped: bool,
    pub bar: f32,
    pub volume: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Change {
    pub fade: f32,
    pub at_bar: bool,
}

pub(crate) struct Dial(AtomicU32);

pub(crate) struct Dials {
    pub volume: Dial,
    pub duck: Dial,
    pub paused: Dial,
    pub gaps: AtomicU32,
}

pub(crate) struct DeckDials {
    pub layers: [Dial; MOST_LAYERS],
    pub glide: Dial,
    pub played: AtomicU64,
    pub ended: Dial,
}

pub struct Music {
    dials: Arc<Dials>,
    now: Option<(Arc<DeckDials>, u32)>,
    orders: SyncSender<Order>,
    spent: Receiver<Deck>,
    reels: Sender<Reel>,
    #[cfg(target_family = "wasm")]
    worker: Worker,
}

impl Dial {
    pub fn new(value: f32) -> Self {
        Self(AtomicU32::new(value.to_bits()))
    }

    pub fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }

    pub fn set(&self, value: f32) {
        self.0.store(value.to_bits(), Ordering::Relaxed);
    }
}

impl Default for Change {
    fn default() -> Self {
        Self {
            fade: 1.5,
            at_bar: false,
        }
    }
}

impl Song {
    pub fn new(track: Track) -> Self {
        Self::layered(vec![track])
    }

    pub fn layered(layers: Vec<Track>) -> Self {
        Self {
            layers,
            looped: true,
            bar: 0.0,
            volume: 1.0,
        }
    }
}

impl Music {
    pub fn new() -> Result<(Self, Band)> {
        let (orders, ordered) = sync_channel(ORDERS);
        let (retired, spent) = sync_channel(ORDERS);
        let (reels, work) = channel();
        let dials = Arc::new(Dials {
            volume: Dial::new(1.0),
            duck: Dial::new(1.0),
            paused: Dial::new(0.0),
            gaps: AtomicU32::new(0),
        });
        let worker = Worker::new(work);
        #[cfg(not(target_family = "wasm"))]
        std::thread::Builder::new()
            .name("music".into())
            .spawn(move || worker.run())
            .map_err(Error::wrap("audio.music", "start thread"))?;
        let band = Band::new(dials.clone(), ordered, retired);
        let music = Self {
            dials,
            now: None,
            orders,
            spent,
            reels,
            #[cfg(target_family = "wasm")]
            worker,
        };
        Ok((music, band))
    }

    pub fn play(&mut self, song: &Song, change: Change) -> Result<()> {
        let refuse = |reason: &str| Error::new("audio.music", reason.to_owned());
        let Some(first) = song.layers.first() else {
            return Err(refuse("a song without layers"));
        };
        if song.layers.len() > MOST_LAYERS {
            return Err(refuse("more than eight layers"));
        }
        if song.layers.iter().any(|layer| layer.rate() != first.rate()) {
            return Err(refuse("layers with different sample rates"));
        }
        let dials = Arc::new(DeckDials {
            layers: std::array::from_fn(|_| Dial::new(1.0)),
            glide: Dial::new(0.0),
            played: AtomicU64::new(0),
            ended: Dial::new(0.0),
        });
        let (reel, deck) = reel::pair(song, &dials);
        self.update();
        let sent = self.orders.try_send(Order {
            deck: Some(deck),
            change,
        });
        sent.map_err(|_| refuse("too many changes at once"))?;
        self.reels.send(reel).map_err(|_| refuse("the thread is gone"))?;
        self.now = Some((dials, first.rate()));
        Ok(())
    }

    pub fn stop(&mut self, fade: f32) {
        let change = Change { fade, at_bar: false };
        if self.orders.try_send(Order { deck: None, change }).is_ok() {
            self.now = None;
        }
    }

    pub fn set_layer(&mut self, layer: usize, level: f32, seconds: f32) {
        if let Some((now, _)) = &self.now
            && let Some(dial) = now.layers.get(layer)
        {
            now.glide.set(seconds);
            dial.set(level.max(0.0));
        }
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.dials.volume.set(volume.max(0.0));
    }

    pub fn duck(&mut self, level: f32) {
        self.dials.duck.set(level.clamp(0.0, 1.0));
    }

    pub fn pause(&mut self, paused: bool) {
        self.dials.paused.set(f32::from(u8::from(paused)));
    }

    pub fn playing(&self) -> bool {
        self.now.as_ref().is_some_and(|(now, _)| now.ended.get() == 0.0)
    }

    pub fn seconds(&self) -> f32 {
        self.now.as_ref().map_or(0.0, |(now, rate)| {
            now.played.load(Ordering::Relaxed) as f32 / *rate as f32
        })
    }

    pub fn gaps(&self) -> u32 {
        self.dials.gaps.load(Ordering::Relaxed)
    }

    pub fn update(&mut self) {
        while self.spent.try_recv().is_ok() {}
        #[cfg(target_family = "wasm")]
        self.worker.turn(3);
    }
}
