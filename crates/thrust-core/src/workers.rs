use crate::{Error, Result};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{Builder, JoinHandle};

pub fn caught<T>(code: &'static str, work: impl FnOnce() -> T) -> Result<T> {
    catch_unwind(AssertUnwindSafe(work)).map_err(|payload| Error::panicked(code, &*payload))
}

pub struct Workers<Job, Done> {
    code: &'static str,
    jobs: Option<SyncSender<Job>>,
    done: Receiver<Result<Done>>,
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
                    if sender.send(caught(code, || work(job))).is_err() {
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
            Ok(done) => done.map(Some),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(self.stopped()),
        }
    }

    pub fn wait(&self) -> Result<Done> {
        self.done.recv().map_err(|_| self.stopped())?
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
    fn a_job_that_panics_answers_with_an_error_and_the_thread_goes_on() {
        let work = |job: u32| if job == 1 { panic!("job {job} broke") } else { job };
        let workers = Workers::new("test.workers", 1, 4, || work).unwrap();
        for job in 0..3 {
            workers.ask(job).unwrap();
        }
        assert_eq!(workers.wait().unwrap(), 0);
        let error = workers.wait().unwrap_err();
        assert_eq!(
            (error.code, error.message.as_str()),
            ("test.workers", "job 1 broke")
        );
        assert_eq!(workers.wait().unwrap(), 2);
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
