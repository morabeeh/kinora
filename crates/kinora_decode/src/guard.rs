//! Running a decoder whose panics would **abort the whole process**.
//!
//! rav1d (our AV1 decoder for AVIF) is driven through its C-compatible API: every call
//! goes through an `extern "C" fn`, and a Rust panic cannot unwind through such a function,
//! so the runtime aborts. `catch_unwind` never sees it. A single flipped bit in an AVIF
//! file was enough to close Kinora (QA finding DEC-02).
//!
//! The way out: run that decoder on its own thread and install a panic hook. The hook runs
//! *before* unwinding starts; for a panic raised in rav1d's source on a guarded thread it
//! reports the failure to the waiting caller and then parks the thread for ever, so
//! unwinding (and the abort) never happens. Other panics unwind as usual.
//! The parked thread and whatever the decoder had allocated are leaked; to bound that,
//! after [`MAX_PARKED`] such failures guarded decoders are refused for this run.
//!
//! Caveat: std runs the hook while holding the panic-hook lock for reading, so a parked
//! thread keeps it for ever. Other panics still work (readers share the lock), but
//! `std::panic::set_hook`/`take_hook` would then block: install hooks at start-up only
//! (the app does, in `logging.rs`). libtest calls `take_hook` when it exits, so the test
//! of a parked panic lives in `tests/guard_abort.rs`, which has its own `main`.

use std::cell::RefCell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Once, mpsc};
use std::time::Duration;

/// Threads we accept to leak before refusing guarded decodes.
pub(crate) const MAX_PARKED: usize = 32;

static PARKED: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// Set on a guarded thread: tells the waiting caller that this thread panicked.
    static ON_PANIC: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
}

fn install_hook() {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        // Chain to whatever hook the app installed (it logs the panic).
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            // Only panics raised inside rav1d can be below its `extern "C"` API; anything
            // else (avif-parse, avif-decode, our code) unwinds normally to `catch_unwind`.
            let in_rav1d = info.location().is_some_and(|l| l.file().contains("rav1d"));
            let notify = if in_rav1d {
                ON_PANIC.with(|slot| slot.borrow_mut().take())
            } else {
                None
            };
            previous(info);
            if let Some(notify) = notify {
                PARKED.fetch_add(1, Ordering::Relaxed);
                tracing::error!("decoder thread panicked across an FFI boundary; parked it");
                notify();
                loop {
                    std::thread::park();
                }
            }
        }));
    });
}

/// Why a guarded run produced no value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Failure {
    /// The decoder panicked (its thread is parked).
    Panicked,
    /// No answer within the time limit (its thread is left running).
    TimedOut,
    /// Too many earlier failures, or no thread could be started.
    Refused,
}

/// Runs `work` on a fresh thread named `name`; panics there never reach the process.
pub(crate) fn run<T: Send + 'static>(
    name: &str,
    timeout: Duration,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, Failure> {
    if PARKED.load(Ordering::Relaxed) >= MAX_PARKED {
        return Err(Failure::Refused);
    }
    install_hook();
    let (tx, rx) = mpsc::channel::<Option<T>>();
    let panic_tx = tx.clone();
    std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(move || {
            ON_PANIC.with(|slot| {
                *slot.borrow_mut() = Some(Box::new(move || {
                    let _ = panic_tx.send(None);
                }));
            });
            let value = work();
            ON_PANIC.with(|slot| slot.borrow_mut().take());
            let _ = tx.send(Some(value));
        })
        .map_err(|_| Failure::Refused)?;
    match rx.recv_timeout(timeout) {
        Ok(Some(value)) => Ok(value),
        Ok(None) | Err(mpsc::RecvTimeoutError::Disconnected) => Err(Failure::Panicked),
        Err(mpsc::RecvTimeoutError::Timeout) => Err(Failure::TimedOut),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_and_timeouts() {
        assert_eq!(run("guard-test", Duration::from_secs(10), || 42), Ok(42));
        let slow = run("guard-test", Duration::from_millis(50), || {
            std::thread::sleep(Duration::from_millis(500));
        });
        assert_eq!(slow, Err(Failure::TimedOut));
    }
}
