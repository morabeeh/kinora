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
        let (keep, stale): (Vec<_>, Vec<_>) = std::mem::take(&mut queue.heap)
            .into_vec()
            .into_iter()
            .partition(|job| job.generation >= generation);
        queue.heap = BinaryHeap::from(keep);
        drop(queue);
        // Dropped outside the lock: a job's captured data may be big (or its `Drop` may
        // touch the pool), and the UI thread is the one calling this (CACHE-02).
        drop(stale);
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
                    Some(job) if job.generation < current => {
                        // Stale: drop it outside the lock (CACHE-02), then look again.
                        drop(queue);
                        drop(job);
                        queue = shared.queue.lock().unwrap_or_else(PoisonError::into_inner);
                    }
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

    /// Runs `f` on another thread and fails (instead of hanging the test run) if it does
    /// not finish in time: the regressions below are deadlocks.
    fn within_5s(f: impl FnOnce() + Send + 'static) {
        let (done_tx, done_rx) = mpsc::channel();
        std::thread::spawn(move || {
            f();
            let _ = done_tx.send(());
        });
        assert!(
            done_rx.recv_timeout(Duration::from_secs(5)).is_ok(),
            "deadlock"
        );
    }

    /// Calls back into the pool when dropped, like captured data whose `Drop` submits
    /// follow-up work or reads the queue length.
    type PoolSlot = Arc<Mutex<Option<std::sync::Weak<WorkerPool<u32, u32>>>>>;
    struct TouchesPoolOnDrop(PoolSlot);
    impl Drop for TouchesPoolOnDrop {
        fn drop(&mut self) {
            if let Some(pool) = self
                .0
                .lock()
                .unwrap()
                .as_ref()
                .and_then(std::sync::Weak::upgrade)
            {
                let _ = pool.queued();
            }
        }
    }

    #[test]
    fn stale_jobs_are_dropped_outside_the_lock() {
        within_5s(|| {
            let slot = Arc::new(Mutex::new(None));
            let pool: Arc<WorkerPool<u32, u32>> =
                Arc::new(WorkerPool::new(1, "test", |_| {}).unwrap());
            *slot.lock().unwrap() = Some(Arc::downgrade(&pool));
            let (gate_tx, gate_rx) = mpsc::channel::<()>();
            pool.submit(0, 0, move || {
                gate_rx.recv().unwrap();
                0
            });
            std::thread::sleep(Duration::from_millis(50));
            let guard = TouchesPoolOnDrop(Arc::clone(&slot));
            pool.submit(1, 1, move || {
                drop(guard);
                1
            });
            pool.advance_generation(); // drops the queued job (and its guard) here
            gate_tx.send(()).unwrap();
            *slot.lock().unwrap() = None;
        });
    }

    #[test]
    fn shutdown_drops_queued_jobs_without_running_them() {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let pool = WorkerPool::new(1, "test", move |c: Completed<u32, u32>| {
            tx.lock().unwrap().send(c.key).unwrap();
        })
        .unwrap();
        let (gate_tx, gate_rx) = mpsc::channel::<()>();
        pool.submit(0, 0, move || {
            let _ = gate_rx.recv_timeout(Duration::from_millis(200));
            0
        });
        std::thread::sleep(Duration::from_millis(50));
        for i in 1..100 {
            pool.submit(i, 1, move || i);
        }
        drop(gate_tx);
        drop(pool); // joins: the running job finishes, the 99 queued ones never start
        let ran: Vec<u32> = rx.try_iter().collect();
        assert_eq!(ran, [0]);
    }

    #[test]
    fn a_panicking_callback_does_not_kill_the_worker() {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let pool = WorkerPool::new(1, "test", move |c: Completed<u32, u32>| {
            assert!(c.key != 1, "callback panics for key 1");
            tx.lock().unwrap().send(c.key).unwrap();
        })
        .unwrap();
        pool.submit(1, 0, || 1);
        pool.submit(2, 0, || 2);
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)).ok(), Some(2));
    }

    #[test]
    fn running_jobs_report_their_old_generation() {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let pool = WorkerPool::new(1, "test", move |c: Completed<u32, u32>| {
            tx.lock().unwrap().send((c.key, c.generation)).unwrap();
        })
        .unwrap();
        let (gate_tx, gate_rx) = mpsc::channel::<()>();
        pool.submit(7, 0, move || {
            gate_rx.recv().unwrap();
            7
        });
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(pool.advance_generation(), 1);
        pool.submit(8, 0, || 8);
        gate_tx.send(()).unwrap();
        let got: Vec<_> = (0..2)
            .map(|_| rx.recv_timeout(Duration::from_secs(5)).unwrap())
            .collect();
        assert_eq!(got, [(7, 0), (8, 1)]);
    }

    #[test]
    fn many_threads_many_jobs_no_loss() {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let pool = Arc::new(
            WorkerPool::new(8, "test", move |c: Completed<u32, u32>| {
                tx.lock().unwrap().send(c.result.unwrap()).unwrap();
            })
            .unwrap(),
        );
        let submitters: Vec<_> = (0..4u32)
            .map(|t| {
                let pool = Arc::clone(&pool);
                std::thread::spawn(move || {
                    for i in 0..500 {
                        let v = t * 1000 + i;
                        pool.submit(v, u8::try_from(i % 4).unwrap(), move || v);
                    }
                })
            })
            .collect();
        for s in submitters {
            s.join().unwrap();
        }
        let mut got: Vec<u32> = (0..2000)
            .map(|_| rx.recv_timeout(Duration::from_secs(10)).unwrap())
            .collect();
        got.sort_unstable();
        let mut want: Vec<u32> = (0..4)
            .flat_map(|t| (0..500).map(move |i| t * 1000 + i))
            .collect();
        want.sort_unstable();
        assert_eq!(got, want);
    }
}
