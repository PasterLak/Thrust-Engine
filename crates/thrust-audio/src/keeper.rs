use crate::{Frame, Source};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, channel, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{Builder, JoinHandle};
use std::time::{Duration, Instant};
use thrust_core::{Error, Result};

const PAUSE: Duration = Duration::from_secs(1);

type Home = Arc<Mutex<Option<Box<dyn Source>>>>;

pub(crate) struct Loan {
    source: Option<Box<dyn Source>>,
    home: Home,
}

impl Loan {
    pub fn fill(&mut self, frames: &mut [Frame], rate: f32) {
        if let Some(source) = &mut self.source {
            source.fill(frames, rate);
        }
    }
}

impl Drop for Loan {
    fn drop(&mut self) {
        *self.home.lock().unwrap_or_else(PoisonError::into_inner) = self.source.take();
    }
}

pub(crate) trait Line: Sized {
    fn open(loan: Loan, alarm: Alarm) -> Result<Self>;
    fn play(&self, playing: bool) -> Result<()>;
}

enum Order {
    Play(bool, SyncSender<Result<()>>),
    Lost(u32),
    Stop,
}

pub(crate) struct Alarm {
    orders: Sender<Order>,
    line: u32,
}

impl Alarm {
    pub fn ring(&self) {
        let _ = self.orders.send(Order::Lost(self.line));
    }
}

pub(crate) struct Keeper {
    orders: Sender<Order>,
    lost: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

struct Watch<L> {
    home: Home,
    alarms: Sender<Order>,
    lost: Arc<AtomicBool>,
    line: Option<L>,
    number: u32,
    playing: bool,
    opened: Instant,
}

fn stopped() -> Error {
    Error::new("audio.stream", "the audio thread stopped")
}

impl<L: Line> Watch<L> {
    fn open(&mut self) -> Result<()> {
        self.line = None;
        self.number = self.number.wrapping_add(1);
        self.opened = Instant::now();
        let source = self.home.lock().unwrap_or_else(PoisonError::into_inner).take();
        let loan = Loan {
            source,
            home: self.home.clone(),
        };
        let alarm = Alarm {
            orders: self.alarms.clone(),
            line: self.number,
        };
        let line = L::open(loan, alarm)?;
        line.play(self.playing)?;
        self.line = Some(line);
        self.lost.store(false, Ordering::Relaxed);
        Ok(())
    }

    fn run(mut self, orders: &Receiver<Order>, pause: Duration) {
        loop {
            let order = if self.lost.load(Ordering::Relaxed) {
                let left = pause.saturating_sub(self.opened.elapsed());
                match orders.recv_timeout(left) {
                    Ok(order) => order,
                    Err(RecvTimeoutError::Timeout) => {
                        let _ = self.open();
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            } else {
                match orders.recv() {
                    Ok(order) => order,
                    Err(_) => return,
                }
            };
            match order {
                Order::Play(playing, answer) => {
                    self.playing = playing;
                    let line = self.line.as_ref();
                    let _ = answer.send(line.map_or(Ok(()), |line| line.play(playing)));
                }
                Order::Lost(line) if line == self.number => {
                    self.lost.store(true, Ordering::Relaxed);
                    self.line = None;
                }
                Order::Lost(_) => {}
                Order::Stop => return,
            }
        }
    }
}

impl Keeper {
    pub fn start<L: Line>(source: impl Source) -> Result<Self> {
        Self::start_with::<L>(source, PAUSE)
    }

    fn start_with<L: Line>(source: impl Source, pause: Duration) -> Result<Self> {
        let (sender, orders) = channel();
        let (answer, ready) = sync_channel(1);
        let lost = Arc::new(AtomicBool::new(false));
        let (alarms, flag) = (sender.clone(), lost.clone());
        let home: Home = Arc::new(Mutex::new(Some(Box::new(source))));
        let run = move || {
            let mut watch = Watch::<L> {
                home,
                alarms,
                lost: flag,
                line: None,
                number: 0,
                playing: true,
                opened: Instant::now(),
            };
            let opened = watch.open();
            let sound = opened.is_ok();
            let _ = answer.send(opened);
            if sound {
                watch.run(&orders, pause);
            }
        };
        let thread = Builder::new().name("audio.keeper".into()).spawn(run);
        let keeper = Self {
            orders: sender,
            lost,
            thread: Some(thread.map_err(Error::wrap("audio.stream", "audio thread"))?),
        };
        ready.recv().map_err(|_| stopped())??;
        Ok(keeper)
    }

    pub fn is_lost(&self) -> bool {
        self.lost.load(Ordering::Relaxed)
    }

    pub fn set_playing(&self, playing: bool) -> Result<()> {
        let (sender, answer) = sync_channel(1);
        self.orders
            .send(Order::Play(playing, sender))
            .map_err(|_| stopped())?;
        answer.recv().map_err(|_| stopped())?
    }
}

impl Drop for Keeper {
    fn drop(&mut self) {
        let _ = self.orders.send(Order::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;

    static DEVICES: Mutex<Vec<(Alarm, Arc<AtomicBool>)>> = Mutex::new(Vec::new());
    static TRIES: AtomicU32 = AtomicU32::new(0);
    static PLUGGED: AtomicBool = AtomicBool::new(true);
    static FILLED: AtomicU32 = AtomicU32::new(0);

    struct Fake {
        playing: Arc<AtomicBool>,
        _loan: Loan,
    }

    impl Line for Fake {
        fn open(mut loan: Loan, alarm: Alarm) -> Result<Self> {
            TRIES.fetch_add(1, Ordering::SeqCst);
            if !PLUGGED.load(Ordering::SeqCst) {
                return Err(Error::new("audio.device", "no output device"));
            }
            loan.fill(&mut [Frame::default()], 48_000.0);
            let playing = Arc::new(AtomicBool::new(false));
            DEVICES.lock().unwrap().push((alarm, playing.clone()));
            Ok(Self { playing, _loan: loan })
        }

        fn play(&self, playing: bool) -> Result<()> {
            self.playing.store(playing, Ordering::SeqCst);
            Ok(())
        }
    }

    struct Tone;

    impl Source for Tone {
        fn fill(&mut self, _: &mut [Frame], _: f32) {
            FILLED.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn until(ready: impl Fn() -> bool) {
        let start = Instant::now();
        while !ready() {
            assert!(start.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn a_lost_device_is_noticed_and_the_same_source_plays_on_the_next_one() {
        let keeper = Keeper::start_with::<Fake>(Tone, Duration::from_millis(5)).unwrap();
        assert!(!keeper.is_lost() && DEVICES.lock().unwrap()[0].1.load(Ordering::SeqCst));
        PLUGGED.store(false, Ordering::SeqCst);
        DEVICES.lock().unwrap()[0].0.ring();
        until(|| keeper.is_lost() && TRIES.load(Ordering::SeqCst) > 3);
        keeper.set_playing(false).unwrap();
        PLUGGED.store(true, Ordering::SeqCst);
        until(|| !keeper.is_lost());
        assert_eq!(FILLED.load(Ordering::SeqCst), 2);
        assert!(!DEVICES.lock().unwrap()[1].1.load(Ordering::SeqCst));
        keeper.set_playing(true).unwrap();
        assert!(DEVICES.lock().unwrap()[1].1.load(Ordering::SeqCst));
        DEVICES.lock().unwrap()[0].0.ring();
        keeper.set_playing(true).unwrap();
        assert!(!keeper.is_lost());
        drop(keeper);
        PLUGGED.store(false, Ordering::SeqCst);
        assert!(Keeper::start_with::<Fake>(Tone, PAUSE).is_err());
    }
}
