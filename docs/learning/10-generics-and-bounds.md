# 10 — Generics and trait bounds (≈ generic type constraints)

**In plain words:** same idea as C# generics, but the constraints are checked once at compile time and the code is specialised per type (like C# value-type generics), so there is no boxing or virtual call.

| C# | Rust | In our code |
|---|---|---|
| `class Cache<TKey, TValue> where TKey : IEquatable<TKey>` | `struct ByteLru<K, V>` + `impl<K: Eq + Hash + Clone, V> ByteLru<K, V>` | `crates/kinora_cache/src/lru.rs` |
| `where T : class, new()` | `where T: Send + 'static` (traits **and** lifetimes) | `WorkerPool<K: Send + 'static, R: Send + 'static>` in `pool.rs` |
| parameter of interface type | `impl Trait` in argument position = "any type implementing it" (still static dispatch) | `on_done: impl Fn(Completed<K, R>) + Send + Sync + 'static` |
| `IComparable<T>` | `Ord` / `PartialOrd`; we implement `Ord` for `Job` so `BinaryHeap` pops the most urgent job first | `impl Ord for Job` in `pool.rs` |

## Bounds go where they are needed
`ByteLru::new` needs nothing special from `K`, but `insert` needs to hash and clone keys, so the bounds sit on the `impl` block. If you try to use `ByteLru<f64, …>` (floats aren't `Eq`), the compiler tells you at the call site, with no runtime surprise.

## `dyn` vs generics
`Box<dyn Fn…>` (note 06) = one compiled body, call through a vtable (like an interface reference). Generics = one compiled copy per type, direct calls. We use `dyn` only when we must **store** different closures in one place (the job queue, the completion callback).
