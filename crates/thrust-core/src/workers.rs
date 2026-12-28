use crate::{Error, Result};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{Builder, JoinHandle};

pub struct Workers<Job, Done> {
    code: &'static str,
    jobs: Option<SyncSender<Job>>,
    done: Receiver<Done>,
    threads: Vec<JoinHandle<()>>,
}

impl<Job: Send + 'static, Done: Send + 'static> Workers<Job, Done> {
    pub fn new<Work: FnMut(Job) -> Done + Send + 'static>(
        code: &'static str,
        count: usize,
        most: usize,
        work: impl Fn() -> Work,
    ) -> Result<Self> {
        let (jobs, queue) = sync_channel::<Job>(most);
        let (sender, done) = sync_channel(most);
        let queue = Arc::new(Mutex::new(queue));
        let start = |_| {
            let (queue, sender, mut work) = (queue.clone(), sender.clone(), work());
            let next = move || queue.lock().unwrap_or_else(PoisonError::into_inner).recv().ok();
            let run = move || {
                while let Some(job) = next() {
                    if sender.send(work(job)).is_err() {
                        return;
                    }
                }
            };
            let thread = Builder::new().name(code.into()).spawn(run);
            thread.map_err(Error::wrap(code, "worker thread"))
        };
        let threads = (0..count).map(start).collect::<Result<_>>()?;
        Ok(Self {
            code,
            jobs: Some(jobs),
            done,
            threads,
        })
    }

    fn stopped(&self) -> Error {
        Error::new(self.code, "the worker threads stopped")
    }

    pub fn ask(&self, job: Job) -> Result<()> {
        let jobs = self.jobs.as_ref().ok_or_else(|| self.stopped())?;
        jobs.send(job).map_err(|_| self.stopped())
    }

    pub fn take(&self) -> Result<Option<Done>> {
        match self.done.try_recv() {
            Ok(done) => Ok(Some(done)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(self.stopped()),
        }
    }

    pub fn wait(&self) -> Result<Done> {
        self.done.recv().map_err(|_| self.stopped())
    }
}

impl<Job, Done> Drop for Workers<Job, Done> {
    fn drop(&mut self) {
        self.jobs = None;
        while self.done.recv().is_ok() {}
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_job_is_done_once() {
        let workers = Workers::new("test.workers", 3, 8, || |job: u32| job * 2).unwrap();
        for job in 0..8 {
            workers.ask(job).unwrap();
        }
        let mut done: Vec<_> = (0..8).filter_map(|_| workers.wait().ok()).collect();
        done.sort_unstable();
        assert_eq!(done, [0, 2, 4, 6, 8, 10, 12, 14]);
        assert!(workers.take().unwrap().is_none());
    }

    #[test]
    fn unread_answers_do_not_block_the_end() {
        let workers = Workers::new("test.workers", 2, 2, || |job: u32| vec![job; 100]).unwrap();
        for job in 0..4 {
            workers.ask(job).unwrap();
        }
    }
}
