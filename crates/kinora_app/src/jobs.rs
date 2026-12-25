//! Book-keeping for background jobs on a [`kinora_cache::WorkerPool`]: which jobs are still
//! worth waiting for, and whether a result that arrives is still wanted.
//!
//! Two problems this solves (QA CACHE-03 / CACHE-04):
//! - A new pool generation drops *queued* jobs, but a job that is already *running* keeps
//!   going. Forgetting it too (as a plain `pending.clear()` did) made A → B → A while A
//!   decodes queue a second decode of A behind the first one; on Lite's single worker the
//!   neighbours then waited a whole extra decode. Jobs that started stay tracked here.
//! - A result for a file that changed meanwhile (overwritten by Save, modified on disk,
//!   trashed) must not go back into a cache. Every job gets a ticket number; [`forget`]
//!   drops the ticket, so a late result no longer matches and is ignored.
//!
//! [`forget`]: Tracker::forget

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The key a pool job is submitted under: the caller's key plus its ticket number.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Tagged<K> {
    /// The caller's key (e.g. path + kind).
    pub key: K,
    /// The ticket number from [`Tracker::begin`].
    pub ticket: u64,
}

/// Handed to the job closure: call [`Started::mark`] first thing on the worker.
#[derive(Debug, Clone)]
pub struct Started(Arc<AtomicBool>);

impl Started {
    /// The job is running now (it will deliver a result).
    pub fn mark(&self) {
        self.0.store(true, Ordering::Release);
    }
}

#[derive(Debug)]
struct Entry {
    ticket: u64,
    started: Arc<AtomicBool>,
}

/// Jobs submitted and not yet delivered.
#[derive(Debug)]
pub struct Tracker<K> {
    pending: HashMap<K, Entry>,
    next_ticket: u64,
}

impl<K> Default for Tracker<K> {
    fn default() -> Self {
        Self {
            pending: HashMap::new(),
            next_ticket: 1,
        }
    }
}

impl<K: Hash + Eq + Clone> Tracker<K> {
    /// Registers a job for `key`. `None` if one is already pending (don't submit again).
    pub fn begin(&mut self, key: &K) -> Option<(Tagged<K>, Started)> {
        if self.pending.contains_key(key) {
            return None;
        }
        let ticket = self.next_ticket;
        self.next_ticket = self.next_ticket.wrapping_add(1);
        let started = Arc::new(AtomicBool::new(false));
        self.pending.insert(
            key.clone(),
            Entry {
                ticket,
                started: Arc::clone(&started),
            },
        );
        Some((
            Tagged {
                key: key.clone(),
                ticket,
            },
            Started(started),
        ))
    }

    /// Call right *after* `WorkerPool::advance_generation`: jobs that never started were
    /// dropped by the pool and are forgotten; running ones stay (their result still comes).
    pub fn generation_advanced(&mut self) {
        self.pending
            .retain(|_, entry| entry.started.load(Ordering::Acquire));
    }

    /// A result arrived. `true` if it is the one we wait for (it is then no longer
    /// pending); `false` for a result of a forgotten or replaced job (ignore it).
    pub fn finish(&mut self, tagged: &Tagged<K>) -> bool {
        match self.pending.get(&tagged.key) {
            Some(entry) if entry.ticket == tagged.ticket => {
                self.pending.remove(&tagged.key);
                true
            }
            _ => false,
        }
    }

    /// Stops waiting for `key`: a result still on its way will be ignored.
    pub fn forget(&mut self, key: &K) {
        self.pending.remove(key);
    }

    /// Stops waiting for every key that matches.
    pub fn forget_where(&mut self, mut matches: impl FnMut(&K) -> bool) {
        self.pending.retain(|key, _| !matches(key));
    }

    /// Nothing pending.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    /// A job for `key` is pending.
    #[must_use]
    pub fn contains(&self, key: &K) -> bool {
        self.pending.contains_key(key)
    }

    /// Forgets everything (e.g. the list was replaced).
    pub fn clear(&mut self) {
        self.pending.clear();
    }
}

/// One memory budget shared by every decode that runs at the same time (QA DEC-26).
///
/// Each decode passes a cap to the decoder (`Request::max_bytes`); decoders refuse images
/// whose pixels don't fit it. The cap used to be RAM/3 *per decode*, but the screen decode,
/// the neighbour preloads, the full-resolution decode and the filmstrip run at once, so
/// several images that each fit (a 16383² WebP bomb, or just big panoramas) could together
/// need more memory than the PC has and the app aborted on a failed allocation (Windows has
/// no overcommit). Now every decode first reserves its cap here and passes the granted
/// amount: the caps of all running decodes never add up to more than `total`.
///
/// C#: like a `SemaphoreSlim` counting bytes instead of slots.
#[derive(Debug, Clone)]
pub struct MemoryBudget {
    shared: Arc<(std::sync::Mutex<u64>, std::sync::Condvar)>,
    total: u64,
}

/// Bytes reserved from a [`MemoryBudget`]; given back on drop (also on a panic).
#[derive(Debug)]
pub struct Reservation {
    budget: MemoryBudget,
    bytes: u64,
}

impl Reservation {
    /// The cap to pass to the decoder.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        let (lock, wake) = &*self.budget.shared;
        let mut free = lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *free = free.saturating_add(self.bytes).min(self.budget.total);
        drop(free);
        wake.notify_all();
    }
}

impl MemoryBudget {
    /// A budget of `total` bytes.
    #[must_use]
    pub fn new(total: u64) -> Self {
        Self {
            shared: Arc::new((std::sync::Mutex::new(total), std::sync::Condvar::new())),
            total,
        }
    }

    /// Reserves up to `want` bytes, waiting while less than `floor` is free (worker
    /// threads only, never the UI thread). Grants what is free, at most `want`; a request
    /// bigger than the whole budget gets the whole budget once everything is free.
    pub fn reserve(&self, want: u64, floor: u64) -> Reservation {
        let floor = floor.min(want).min(self.total);
        let (lock, wake) = &*self.shared;
        let mut free = lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        while *free < floor {
            free = wake
                .wait(free)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        let bytes = want.min(*free);
        *free -= bytes;
        Reservation {
            budget: self.clone(),
            bytes,
        }
    }

    /// Bytes not reserved right now.
    #[cfg(test)]
    #[must_use]
    pub fn free(&self) -> u64 {
        *self
            .shared
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use kinora_cache::{Completed, WorkerPool};

    use super::*;

    #[test]
    fn budget_grants_what_is_free_and_waits_below_the_floor() {
        let budget = MemoryBudget::new(1000);
        let a = budget.reserve(700, 100);
        assert_eq!(a.bytes(), 700);
        let b = budget.reserve(700, 100);
        assert_eq!(b.bytes(), 300, "only what is free");
        assert_eq!(budget.free(), 0);
        // A third decode waits until one finishes.
        let waiter = {
            let budget = budget.clone();
            std::thread::spawn(move || budget.reserve(500, 100).bytes())
        };
        std::thread::sleep(Duration::from_millis(50));
        assert!(!waiter.is_finished());
        drop(a);
        assert_eq!(waiter.join().unwrap(), 500);
        drop(b);
        assert_eq!(budget.free(), 1000);
        assert_eq!(
            budget.reserve(5000, 5000).bytes(),
            1000,
            "capped at the total"
        );
    }

    #[test]
    fn concurrent_reservations_never_exceed_the_total() {
        let budget = MemoryBudget::new(10_000);
        let peak = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let in_use = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let threads: Vec<_> = (0..12u64)
            .map(|t| {
                let (budget, peak, in_use) =
                    (budget.clone(), Arc::clone(&peak), Arc::clone(&in_use));
                std::thread::spawn(move || {
                    for i in 0..200u64 {
                        let r = budget.reserve(1000 + (t * 37 + i * 101) % 6000, 500);
                        let now = in_use.fetch_add(r.bytes(), Ordering::SeqCst) + r.bytes();
                        peak.fetch_max(now, Ordering::SeqCst);
                        std::thread::yield_now();
                        in_use.fetch_sub(r.bytes(), Ordering::SeqCst);
                    }
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        assert!(peak.load(Ordering::SeqCst) <= 10_000);
        assert_eq!(budget.free(), 10_000);
    }

    #[test]
    fn reservation_is_returned_when_the_job_panics() {
        let budget = MemoryBudget::new(100);
        let b = budget.clone();
        let _ = std::thread::spawn(move || {
            let _r = b.reserve(100, 100);
            panic!("decoder bug");
        })
        .join();
        assert_eq!(budget.free(), 100);
    }

    #[test]
    fn running_job_survives_a_new_generation_queued_one_does_not() {
        let mut tracker = Tracker::default();
        let (running, running_started) = tracker.begin(&"a").unwrap();
        let (_queued, _queued_started) = tracker.begin(&"b").unwrap();
        running_started.mark();
        tracker.generation_advanced();
        assert!(tracker.contains(&"a"));
        assert!(!tracker.contains(&"b"));
        // A → B → A: no second job for "a" while the first runs.
        assert!(tracker.begin(&"a").is_none());
        assert!(tracker.finish(&running));
        assert!(tracker.is_empty());
    }

    #[test]
    fn forgotten_result_is_ignored_even_after_a_new_job_for_the_key() {
        let mut tracker = Tracker::default();
        let (old, _) = tracker.begin(&"photo").unwrap();
        tracker.forget(&"photo");
        let (new, _) = tracker.begin(&"photo").unwrap();
        assert!(!tracker.finish(&old), "the pre-save result must be dropped");
        assert!(tracker.contains(&"photo"));
        assert!(tracker.finish(&new));
        assert!(!tracker.finish(&new), "delivered once");
    }

    #[test]
    fn forget_where_matches_every_kind_of_a_path() {
        let mut tracker = Tracker::default();
        for key in [("a", 1), ("a", 2), ("b", 1)] {
            let _ = tracker.begin(&key);
        }
        tracker.forget_where(|(path, _)| *path == "a");
        assert!(!tracker.contains(&("a", 1)) && !tracker.contains(&("a", 2)));
        assert!(tracker.contains(&("b", 1)));
    }

    /// The CACHE-03 scenario on a real one-worker pool (Lite): A runs, the user goes to B
    /// and back to A; A must be decoded once, not twice.
    #[test]
    fn a_b_a_on_one_worker_decodes_a_once() {
        let (tx, rx) = mpsc::channel::<Completed<Tagged<&str>, &str>>();
        let pool = WorkerPool::new(1, "test", move |done| {
            let _ = tx.send(done);
        })
        .unwrap();
        let (gate_tx, gate_rx) = mpsc::channel::<()>();
        let gate = std::sync::Mutex::new(Some(gate_rx));
        let runs = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut tracker = Tracker::default();
        let submit = |tracker: &mut Tracker<&'static str>, key: &'static str| {
            let Some((tagged, started)) = tracker.begin(&key) else {
                return;
            };
            let wait = if key == "a" {
                gate.lock().unwrap().take()
            } else {
                None
            };
            let runs = Arc::clone(&runs);
            pool.submit(tagged, 0, move || {
                started.mark();
                if let Some(wait) = wait {
                    let _ = wait.recv_timeout(Duration::from_secs(5));
                }
                if key == "a" {
                    runs.fetch_add(1, Ordering::SeqCst);
                }
                key
            });
        };
        submit(&mut tracker, "a");
        // Wait until "a" runs.
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while pool.queued() > 0 && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(20));
        // → B
        pool.advance_generation();
        tracker.generation_advanced();
        submit(&mut tracker, "b");
        // → A again
        pool.advance_generation();
        tracker.generation_advanced();
        submit(&mut tracker, "a");
        gate_tx.send(()).unwrap();
        let done = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(done.key.key, "a");
        assert!(tracker.finish(&done.key));
        // Nothing else may arrive: "b" was dropped as stale, "a" was not queued twice.
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
        assert_eq!(runs.load(Ordering::SeqCst), 1);
    }
}
