//! A send under way, as the window sees it and stops it: the bytes of
//! the file going now read from the disk, when a byte last moved, and
//! the stop.
//!
//! A file's body is read from the disk only as fast as the connection
//! takes it (ureq writes what it reads, through a small buffer), so the
//! bytes read are the bytes sent, within that buffer. That gives the
//! window a progress worth showing, and the send a way to tell a
//! connection that stalls from one that is only slow: [`watch`] gives
//! up on a call once no byte has moved for its stall time, however
//! long the file, rather than after a fixed time that a large file on
//! a slow uplink would overrun.

use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::{Error, Result};

/// How long a body may stand still before the call is given up.
pub const STALL: Duration = Duration::from_secs(60);

/// A send's state, shared between the send's thread and the window.
#[derive(Debug)]
pub struct Run {
    stop: AtomicBool,
    /// The bytes of the file going now read from the disk.
    read: AtomicU64,
    /// The file's body is read to its end: what is left is the
    /// server's answer, which has a time limit of its own.
    read_all: AtomicBool,
    /// When a byte last moved, or the file began.
    moved: Mutex<Instant>,
}

impl Default for Run {
    fn default() -> Self {
        Self {
            stop: AtomicBool::new(false),
            read: AtomicU64::new(0),
            read_all: AtomicBool::new(false),
            moved: Mutex::new(Instant::now()),
        }
    }
}

impl Run {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Ask the send to stop: between files, or in the middle of one.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    /// The bytes of the file going now read so far.
    pub fn read(&self) -> u64 {
        self.read.load(Ordering::Relaxed)
    }

    /// A new file begins: nothing of it read yet, and the stall's clock
    /// starts again.
    pub fn begin_file(&self) {
        self.read.store(0, Ordering::Relaxed);
        self.read_all.store(false, Ordering::Relaxed);
        self.touch();
    }

    fn touch(&self) {
        *self.moved.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
    }

    /// How long since a byte last moved.
    fn idle(&self) -> Duration {
        self.moved
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .elapsed()
    }
}

/// `inner` read through, each byte counted on `run`. Once `run` is
/// stopped, or the call given up, a read is an error, so a connection
/// that comes back ends the call rather than finish sending.
pub struct Counted<R> {
    inner: R,
    run: Arc<Run>,
    given_up: Arc<AtomicBool>,
}

impl<R> Counted<R> {
    pub fn new(inner: R, run: Arc<Run>, given_up: Arc<AtomicBool>) -> Self {
        Self {
            inner,
            run,
            given_up,
        }
    }
}

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.run.stopped() || self.given_up.load(Ordering::SeqCst) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Interrupted,
                "the send was stopped",
            ));
        }
        let n = self.inner.read(buf)?;
        if n == 0 {
            self.run.read_all.store(true, Ordering::Relaxed);
        } else {
            self.run.read.fetch_add(n as u64, Ordering::Relaxed);
        }
        self.run.touch();
        Ok(n)
    }
}

/// `work` run on a thread of its own and waited for, unless `run` is
/// stopped ([`Error::Canceled`]) or its body stands still for `stall`
/// before it is read to its end ([`Error::Transport`]): the call is
/// then left behind, its reads failing from then on, and the send goes
/// on without waiting for a socket that may never answer.
pub fn watch<T: Send + 'static>(
    run: &Arc<Run>,
    given_up: &Arc<AtomicBool>,
    stall: Duration,
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    let (tx, rx) = channel();
    std::thread::Builder::new()
        .name("send-call".into())
        .spawn(move || {
            let _ = tx.send(work());
        })
        .map_err(|e| Error::Transport(format!("no thread to send on: {e}")))?;
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(result) => return result,
            Err(RecvTimeoutError::Disconnected) => {
                return Err(Error::Transport("the send's thread ended".into()));
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        if run.stopped() {
            given_up.store(true, Ordering::SeqCst);
            log::info!(
                "send: stopped in the middle of a file, {} of it read; its call left behind",
                crate::size_words(run.read())
            );
            return Err(Error::Canceled);
        }
        if !run.read_all.load(Ordering::Relaxed) && run.idle() >= stall {
            given_up.store(true, Ordering::SeqCst);
            log::warn!(
                "send: nothing moved for {} s, {} of the file read; its call left behind",
                stall.as_secs(),
                crate::size_words(run.read())
            );
            return Err(Error::Transport(format!(
                "the connection stalled: nothing could be sent for {} s",
                stall.as_secs()
            )));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_is_counted_and_a_stop_ends_the_reads() {
        let run = Run::new();
        run.begin_file();
        let given_up = Arc::new(AtomicBool::new(false));
        let mut r = Counted::new(&b"0123456789"[..], run.clone(), given_up.clone());
        let mut buf = [0u8; 4];
        assert_eq!(r.read(&mut buf).unwrap(), 4);
        assert_eq!(run.read(), 4);
        run.stop();
        assert!(r.read(&mut buf).is_err());
        // A new file starts its count again.
        run.begin_file();
        assert_eq!(run.read(), 0);
    }

    #[test]
    fn a_call_that_answers_is_its_answer() {
        let run = Run::new();
        let given_up = Arc::new(AtomicBool::new(false));
        let got = watch(&run, &given_up, STALL, || Ok(7)).unwrap();
        assert_eq!(got, 7);
        assert!(!given_up.load(Ordering::SeqCst));
    }

    #[test]
    fn a_body_that_stands_still_is_given_up() {
        let run = Run::new();
        run.begin_file();
        let given_up = Arc::new(AtomicBool::new(false));
        let started = Instant::now();
        let got = watch(&run, &given_up, Duration::from_millis(300), || {
            std::thread::sleep(Duration::from_secs(30));
            Ok(())
        });
        assert!(matches!(got, Err(Error::Transport(s)) if s.contains("stalled")));
        assert!(given_up.load(Ordering::SeqCst));
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn a_body_that_moves_slowly_is_waited_for() {
        let run = Run::new();
        run.begin_file();
        let given_up = Arc::new(AtomicBool::new(false));
        let mover = run.clone();
        let up = given_up.clone();
        // A byte every 100 ms for a second, against a stall of 300 ms:
        // slow, never still.
        let got = watch(&run, &given_up, Duration::from_millis(300), move || {
            let mut r = Counted::new(std::io::repeat(1).take(10), mover, up);
            let mut byte = [0u8; 1];
            while r
                .read(&mut byte)
                .map_err(|e| Error::Transport(e.to_string()))?
                > 0
            {
                std::thread::sleep(Duration::from_millis(100));
            }
            Ok(())
        });
        assert!(got.is_ok(), "{got:?}");
        assert_eq!(run.read(), 10);
    }

    #[test]
    fn a_stop_ends_the_wait_at_once() {
        let run = Run::new();
        run.begin_file();
        let given_up = Arc::new(AtomicBool::new(false));
        let stopper = run.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            stopper.stop();
        });
        let started = Instant::now();
        let got = watch(&run, &given_up, STALL, || {
            std::thread::sleep(Duration::from_secs(30));
            Ok(())
        });
        assert!(matches!(got, Err(Error::Canceled)));
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
