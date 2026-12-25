use super::band::Deck;
use super::{DeckDials, Song};
use crate::decode::Reader;
use crate::{Frame, Track};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
#[cfg(not(target_family = "wasm"))]
use std::{sync::mpsc::RecvTimeoutError, time::Duration};
use thrust_core::Result;

pub(crate) const PART: usize = 1024;
pub(crate) const PARTS: usize = 24;
#[cfg(not(target_family = "wasm"))]
const NAP: Duration = Duration::from_millis(10);

pub(crate) struct Part {
    pub frames: Vec<Frame>,
    pub count: usize,
    pub last: bool,
}

pub(crate) struct Reel {
    layers: Vec<Track>,
    looped: bool,
    readers: Vec<Reader>,
    full: SyncSender<Part>,
    spare: Receiver<Part>,
}

pub(crate) struct Worker {
    work: Receiver<Reel>,
    reels: Vec<Reel>,
}

pub(crate) fn pair(song: &Song, dials: &Arc<DeckDials>) -> (Reel, Deck) {
    let (full, ready) = sync_channel(PARTS);
    let (used, spare) = sync_channel(PARTS);
    let count = song.layers.len();
    for _ in 0..PARTS {
        let _ = used.try_send(Part {
            frames: vec![[0.0; 2]; count * PART],
            count: 0,
            last: false,
        });
    }
    let reel = Reel {
        layers: song.layers.clone(),
        looped: song.looped,
        readers: Vec::with_capacity(count),
        full,
        spare,
    };
    (reel, Deck::new(song, dials.clone(), ready, used))
}

fn read(reader: &mut Reader, track: &Track, looped: bool, out: &mut [Frame]) -> Result<usize> {
    let mut done = 0;
    let mut stuck = false;
    while done < out.len() {
        let end = track.loop_points().filter(|_| looped).map(|[_, end]| end);
        let room = end.map_or(u64::MAX, |end| end.saturating_sub(reader.at()));
        let count = (out.len() - done).min(usize::try_from(room).unwrap_or(usize::MAX));
        let got = reader.read(&mut out[done..done + count])?;
        done += got;
        if got == count && done == out.len() {
            break;
        }
        if !looped || got == 0 && stuck {
            break;
        }
        stuck = got == 0;
        reader.seek(track.loop_points().map_or(0, |[start, _]| start))?;
    }
    Ok(done)
}

impl Reel {
    fn fill(&mut self, part: &mut Part) -> Result<()> {
        if self.readers.is_empty() {
            for layer in &self.layers {
                self.readers.push(layer.reader()?);
            }
        }
        part.count = 0;
        let layers = self.readers.iter_mut().zip(&self.layers);
        for ((reader, track), out) in layers.zip(part.frames.as_chunks_mut::<PART>().0) {
            let count = read(reader, track, self.looped, out)?;
            out[count..].fill([0.0; 2]);
            part.count = part.count.max(count);
        }
        part.last = part.count < PART;
        Ok(())
    }

    fn turn(&mut self, most: usize) -> bool {
        for _ in 0..most {
            let mut part = match self.spare.try_recv() {
                Ok(part) => part,
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => return false,
            };
            if self.fill(&mut part).is_err() {
                (part.count, part.last) = (0, true);
            }
            let last = part.last;
            if self.full.try_send(part).is_err() || last {
                return false;
            }
        }
        true
    }
}

impl Worker {
    pub fn new(work: Receiver<Reel>) -> Self {
        Self {
            work,
            reels: Vec::new(),
        }
    }

    pub fn turn(&mut self, most: usize) {
        self.reels.extend(self.work.try_iter());
        self.reels.retain_mut(|reel| reel.turn(most));
    }

    #[cfg(not(target_family = "wasm"))]
    pub fn run(mut self) {
        loop {
            if self.reels.is_empty() {
                let Ok(reel) = self.work.recv() else { return };
                self.reels.push(reel);
            }
            self.turn(PARTS);
            match self.work.recv_timeout(NAP) {
                Ok(reel) => self.reels.push(reel),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => std::thread::sleep(NAP),
            }
        }
    }
}
