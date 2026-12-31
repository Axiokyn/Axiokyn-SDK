//! Passing things between threads and what waits for them: one value, or many.

use std::collections::VecDeque;
use std::future::poll_fn;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker};

struct State<T> {
    queue: VecDeque<T>,
    senders: usize,
    receiver: bool,
    waiting: Option<Waker>,
}

struct Pipe<T>(Mutex<State<T>>);

impl<T> Pipe<T> {
    fn new() -> Arc<Self> {
        Arc::new(Self(Mutex::new(State { queue: VecDeque::new(), senders: 1, receiver: true, waiting: None })))
    }
    fn state(&self) -> MutexGuard<'_, State<T>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn send(&self, v: T) -> Result<(), T> {
        let waiting = {
            let mut s = self.state();
            if !s.receiver {
                return Err(v);
            }
            s.queue.push_back(v);
            s.waiting.take()
        };
        waiting.into_iter().for_each(Waker::wake);
        Ok(())
    }
    fn one_less(&self) {
        let waiting = {
            let mut s = self.state();
            s.senders -= 1;
            if s.senders == 0 { s.waiting.take() } else { None }
        };
        waiting.into_iter().for_each(Waker::wake);
    }
    fn poll(&self, cx: &mut Context) -> Poll<Option<T>> {
        let mut s = self.state();
        match s.queue.pop_front() {
            Some(v) => Poll::Ready(Some(v)),
            None if s.senders == 0 => Poll::Ready(None),
            None => {
                s.waiting = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

/// Nobody is at the other side.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Closed;

impl std::fmt::Display for Closed {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("nobody is at the other side")
    }
}
impl std::error::Error for Closed {}

pub struct Sender<T>(Arc<Pipe<T>>);
pub struct Receiver<T>(Arc<Pipe<T>>);

/// As many values as wanted, in order.
pub fn unbounded<T>() -> (Sender<T>, Receiver<T>) {
    let p = Pipe::new();
    (Sender(p.clone()), Receiver(p))
}

impl<T> Clone for Sender<T> {
    fn clone(&self) -> Self {
        self.0.state().senders += 1;
        Self(self.0.clone())
    }
}
impl<T> Drop for Sender<T> {
    fn drop(&mut self) {
        self.0.one_less();
    }
}
impl<T> Sender<T> {
    /// It never waits.
    pub fn send(&self, v: T) -> Result<(), Closed> {
        self.0.send(v).map_err(|_| Closed)
    }
}

impl<T> Drop for Receiver<T> {
    fn drop(&mut self) {
        let left = {
            let mut s = self.0.state();
            s.receiver = false;
            std::mem::take(&mut s.queue)
        };
        drop(left);
    }
}
impl<T> Receiver<T> {
    /// Waits for the next one; an error when there will be no more.
    pub async fn recv(&self) -> Result<T, Closed> {
        poll_fn(|cx| self.0.poll(cx)).await.ok_or(Closed)
    }
    /// The next one if it is there already.
    pub fn try_recv(&self) -> Option<T> {
        self.0.state().queue.pop_front()
    }
}

/// One value, once.
pub mod oneshot {
    use super::{Arc, Closed, Context, Pipe, Poll};
    use std::pin::Pin;

    pub struct Sender<T>(Arc<Pipe<T>>);
    pub struct Receiver<T>(Arc<Pipe<T>>);

    pub fn channel<T>() -> (Sender<T>, Receiver<T>) {
        let p = Pipe::new();
        (Sender(p.clone()), Receiver(p))
    }

    impl<T> Sender<T> {
        /// The value comes back if nobody waits for it.
        pub fn send(self, v: T) -> Result<(), T> {
            self.0.send(v)
        }
    }
    impl<T> Drop for Sender<T> {
        fn drop(&mut self) {
            self.0.one_less();
        }
    }
    impl<T> Drop for Receiver<T> {
        fn drop(&mut self) {
            self.0.state().receiver = false;
        }
    }
    impl<T> Future for Receiver<T> {
        type Output = Result<T, Closed>;
        fn poll(self: Pin<&mut Self>, cx: &mut Context) -> Poll<Self::Output> {
            self.0.poll(cx).map(|v| v.ok_or(Closed))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::task::block_on;

    #[test]
    fn everything_sent_gets_there() {
        let (tx, rx) = unbounded();
        let threads: Vec<_> = (0..4)
            .map(|t| {
                let tx = tx.clone();
                std::thread::spawn(move || (0..100).for_each(|i| tx.send(t * 100 + i).unwrap()))
            })
            .collect();
        drop(tx);
        let mut all = Vec::new();
        while let Ok(v) = block_on(rx.recv()) {
            all.push(v);
        }
        threads.into_iter().for_each(|t| t.join().unwrap());
        all.sort();
        assert_eq!(all, (0..400).collect::<Vec<_>>());
    }

    #[test]
    fn one_value_or_none() {
        let (tx, rx) = oneshot::channel();
        std::thread::spawn(move || tx.send(5));
        assert_eq!(block_on(rx), Ok(5));
        let (tx, rx) = oneshot::channel::<i32>();
        drop(tx);
        assert_eq!(block_on(rx), Err(Closed));
        let (tx, rx) = oneshot::channel();
        drop(rx);
        assert_eq!(tx.send(1), Err(1));
    }
}
