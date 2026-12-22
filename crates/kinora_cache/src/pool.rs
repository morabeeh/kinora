//! Decode worker pool with priorities, generations and panic isolation (brief §7.5).
//!
//! C# analogy: a few dedicated `Thread`s reading from a `PriorityQueue` guarded by a lock
//! (`Monitor.Wait/Pulse` ≈ our `Mutex` + `Condvar`). There is no async: plain threads
//! keep this easy to reason about.
//!
//! **Generations:** every job carries the generation it was submitted in. When the user
//! navigates, the app calls [`WorkerPool::advance_generation`]; queued jobs from older
//! generations are dropped before they start.

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::JoinHandle;

/// The job panicked; the panic was caught and the worker kept running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JobPanicked;

/// A finished job, handed to the completion callback on the worker thread.
#[derive(Debug)]
pub struct Completed<K, R> {
    /// The key the job was submitted with.
    pub key: K,
    /// Generation the job was submitted in (compare with the current one to spot stale work).
    pub generation: u64,
    /// The job's return value, or `JobPanicked`.
    pub result: Result<R, JobPanicked>,
}

type Work<R> = Box<dyn FnOnce() -> R + Send>;
type Callback<K, R> = Box<dyn Fn(Completed<K, R>) + Send + Sync>;

struct Job<K, R> {
    priority: u8,
    sequence: u64,
    generation: u64,
    key: K,
    work: Work<R>,
}

// BinaryHeap is a max-heap: "greater" = runs first = lower priority number, then older.
impl<K, R> Ord for Job<K, R> {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .priority
            .cmp(&self.priority)
            .then_with(|| other.sequence.cmp(&self.sequence))
    }
}
impl<K, R> PartialOrd for Job<K, R> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl<K, R> PartialEq for Job<K, R> {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl<K, R> Eq for Job<K, R> {}

struct Queue<K, R> {
    heap: BinaryHeap<Job<K, R>>,
    sequence: u64,
    shutdown: bool,
}

struct Shared<K, R> {
    queue: Mutex<Queue<K, R>>,
    wake: Condvar,
    generation: AtomicU64,
    on_done: Callback<K, R>,
}

/// A fixed-size pool of worker threads.
pub struct WorkerPool<K: Send + 'static, R: Send + 'static> {
    shared: Arc<Shared<K, R>>,
    threads: Vec<JoinHandle<()>>,
}

impl<K: Send + 'static, R: Send + 'static> std::fmt::Debug for WorkerPool<K, R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkerPool")
            .field("threads", &self.threads.len())
            .finish_non_exhaustive()
    }
}

impl<K: Send + 'static, R: Send + 'static> WorkerPool<K, R> {
    /// Starts `workers` threads (at least 1). `on_done` runs on the worker thread for every
    /// finished job; forward results to the UI from there (e.g. `slint::invoke_from_event_loop`).
    ///
    /// # Errors
    /// If the OS refuses to create a thread.
    pub fn new(
        workers: usize,
        name: &str,
        on_done: impl Fn(Completed<K, R>) + Send + Sync + 'static,
    ) -> std::io::Result<Self> {
        let shared = Arc::new(Shared {
            queue: Mutex::new(Queue {
                heap: BinaryHeap::new(),
                sequence: 0,
                shutdown: false,
            }),
            wake: Condvar::new(),
            generation: AtomicU64::new(0),
            on_done: Box::new(on_done),
        });
        let mut threads = Vec::new();
        for index in 0..workers.max(1) {
            let shared = Arc::clone(&shared);
            let handle = std::thread::Builder::new()
                .name(format!("{name}-{index}"))
                .spawn(move || worker_loop(&shared))?;
            threads.push(handle);
        }
        Ok(Self { shared, threads })
    }

    /// Queues `work` with `priority` (0 = most urgent) in the current generation.
    pub fn submit(&self, key: K, priority: u8, work: impl FnOnce() -> R + Send + 'static) {
        let generation = self.generation();
        let mut queue = self
            .shared
            .queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        queue.sequence += 1;
        let sequence = queue.sequence;
        queue.heap.push(Job {
            priority,
            sequence,
            generation,
            key,
            work: Box::new(work),
        });
        drop(queue);
        self.shared.wake.notify_one();
    }

    /// Starts a new generation: every queued job from older generations is dropped
    /// (jobs already running finish; their results carry the old generation).
    pub fn advance_generation(&self) -> u64 {
        let generation = self.shared.generation.fetch_add(1, AtomicOrdering::SeqCst) + 1;
        let mut queue = self
            .shared
            .queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        queue.heap.retain(|job| job.generation >= generation);
        generation
    }

    /// The current generation.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.shared.generation.load(AtomicOrdering::SeqCst)
    }

    /// Jobs waiting to start.
    #[must_use]
    pub fn queued(&self) -> usize {
        self.shared
            .queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .heap
            .len()
    }
}

fn worker_loop<K, R>(shared: &Shared<K, R>) {
    loop {
        let job = {
            let mut queue = shared.queue.lock().unwrap_or_else(PoisonError::into_inner);
            loop {
                if queue.shutdown {
                    return;
                }
                let current = shared.generation.load(AtomicOrdering::SeqCst);
                match queue.heap.pop() {
                    Some(job) if job.generation < current => {} // stale: drop it
                    Some(job) => break job,
                    None => {
                        queue = shared
                            .wake
                            .wait(queue)
                            .unwrap_or_else(PoisonError::into_inner);
                    }
                }
            }
        };
        let Job {
            key,
            generation,
            work,
            ..
        } = job;
        // One bad decoder must not kill the app: catch its panic and report it.
        let result = catch_unwind(AssertUnwindSafe(work)).map_err(|_| JobPanicked);
        let callback = AssertUnwindSafe(|| {
            (shared.on_done)(Completed {
                key,
                generation,
                result,
            });
        });
        if catch_unwind(callback).is_err() {
            tracing::error!("completion callback panicked");
        }
    }
}

impl<K: Send + 'static, R: Send + 'static> Drop for WorkerPool<K, R> {
    fn drop(&mut self) {
        self.shared
            .queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .shutdown = true;
        self.shared.wake.notify_all();
        for handle in self.threads.drain(..) {
            if handle.join().is_err() {
                tracing::error!("worker thread panicked outside a job");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    fn collect(rx: &mpsc::Receiver<Completed<u32, u32>>, n: usize) -> Vec<Completed<u32, u32>> {
        (0..n)
            .map(|_| rx.recv_timeout(Duration::from_secs(5)).unwrap())
            .collect()
    }

    #[test]
    fn runs_jobs_and_reports_results() {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let pool =
            WorkerPool::new(2, "test", move |c| tx.lock().unwrap().send(c).unwrap()).unwrap();
        for i in 0..10 {
            pool.submit(i, 1, move || i * 2);
        }
        let mut results: Vec<_> = collect(&rx, 10)
            .into_iter()
            .map(|c| c.result.unwrap())
            .collect();
        results.sort_unstable();
        assert_eq!(results, (0..10).map(|i| i * 2).collect::<Vec<_>>());
    }

    #[test]
    fn priority_order_and_stale_jobs_dropped() {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let pool =
            WorkerPool::new(1, "test", move |c| tx.lock().unwrap().send(c).unwrap()).unwrap();
        // Block the single worker so the queue fills up.
        let (gate_tx, gate_rx) = mpsc::channel::<()>();
        pool.submit(100, 0, move || {
            gate_rx.recv().unwrap();
            100
        });
        std::thread::sleep(Duration::from_millis(50));
        pool.submit(1, 3, || 1); // stale after advance
        pool.advance_generation();
        pool.submit(2, 2, || 2);
        pool.submit(3, 0, || 3);
        pool.submit(4, 1, || 4);
        gate_tx.send(()).unwrap();
        let order: Vec<_> = collect(&rx, 4).into_iter().map(|c| c.key).collect();
        assert_eq!(order, [100, 3, 4, 2]);
        assert!(
            rx.recv_timeout(Duration::from_millis(200)).is_err(),
            "stale job must not run"
        );
    }

    #[test]
    fn panics_are_isolated() {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let pool =
            WorkerPool::new(1, "test", move |c| tx.lock().unwrap().send(c).unwrap()).unwrap();
        pool.submit(1, 0, || panic!("bad decoder"));
        pool.submit(2, 0, || 2);
        let results = collect(&rx, 2);
        assert_eq!(results[0].result, Err(JobPanicked));
        assert_eq!(results[1].result, Ok(2));
    }

    #[test]
    fn drop_joins_threads() {
        let pool: WorkerPool<u32, u32> = WorkerPool::new(3, "test", |_| {}).unwrap();
        pool.submit(1, 0, || 1);
        drop(pool); // must not hang
    }
}
