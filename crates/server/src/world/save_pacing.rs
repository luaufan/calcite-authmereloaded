use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

const IDLE: Duration = Duration::from_secs(10);

pub enum Next<M> {
    Received(M),
    Deferred(M),
    Due,
    Closed,
}

pub struct Pacing<M> {
    deferred: VecDeque<M>,
    rest_until: Instant,
}

impl<M> Pacing<M> {
    pub fn new() -> Pacing<M> {
        Pacing { deferred: VecDeque::new(), rest_until: Instant::now() }
    }

    pub fn next(&mut self, waiting: &Receiver<M>, due: Option<Instant>, mut idle: impl FnMut()) -> Next<M> {
        loop {
            let now = Instant::now();
            if now >= self.rest_until
                && let Some(deferred) = self.deferred.pop_front()
            {
                return Next::Deferred(deferred);
            }
            let received = if self.deferred.is_empty() {
                let until_due = due.map(|due| due.saturating_duration_since(now));
                match waiting.recv_timeout(until_due.unwrap_or(IDLE).min(IDLE)) {
                    Err(RecvTimeoutError::Timeout) if until_due.is_some_and(|wait| wait <= IDLE) => return Next::Due,
                    Err(RecvTimeoutError::Timeout) => {
                        idle();
                        continue;
                    }
                    received => received,
                }
            } else {
                waiting.recv_timeout(self.rest_until.saturating_duration_since(now))
            };
            match received {
                Ok(message) => return Next::Received(message),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Next::Closed,
            }
        }
    }

    pub fn resting(&self) -> bool {
        !self.deferred.is_empty() || Instant::now() < self.rest_until
    }

    pub fn defer(&mut self, message: M) {
        self.deferred.push_back(message);
    }

    pub fn rest(&mut self, rest: Duration) {
        self.rest_until = Instant::now() + rest;
    }

    pub fn take_matching(&mut self, matches: impl Fn(&M) -> bool) -> Vec<M> {
        let (taken, kept): (VecDeque<M>, VecDeque<M>) = self.deferred.drain(..).partition(|message| matches(message));
        self.deferred = kept;
        taken.into()
    }

    pub fn take_all(&mut self) -> Vec<M> {
        self.deferred.drain(..).collect()
    }
}
