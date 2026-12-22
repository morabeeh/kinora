//! Caches and background work for Kinora.
//!
//! - [`ByteLru`]: a least-recently-used cache limited by **bytes**, not item count.
//! - [`WorkerPool`]: a fixed set of decode threads with job **priorities**, **generations**
//!   (stale work is dropped when the user navigates) and panic isolation.

mod lru;
mod pool;

pub use lru::ByteLru;
pub use pool::{Completed, JobPanicked, WorkerPool};
