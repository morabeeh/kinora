//! Byte-budgeted LRU cache.
//!
//! The caches hold a few dozen decoded images at most, so a `HashMap` plus a use counter
//! (O(n) eviction) is simpler and plenty fast. Like a `Dictionary<TKey, TValue>` that
//! forgets the least recently used entries when it gets too big.

use std::collections::HashMap;
use std::hash::Hash;

#[derive(Debug)]
struct Entry<V> {
    value: V,
    bytes: u64,
    last_used: u64,
}

/// LRU cache bounded by a byte budget.
#[derive(Debug)]
pub struct ByteLru<K, V> {
    entries: HashMap<K, Entry<V>>,
    budget: u64,
    /// Exact sum of the entry sizes. `u128` so the sum of many `u64` sizes can never
    /// saturate and drift away from the entries (CACHE-01).
    total: u128,
    clock: u64,
}

impl<K: Eq + Hash + Clone, V> ByteLru<K, V> {
    /// An empty cache holding at most `budget` bytes.
    #[must_use]
    pub fn new(budget: u64) -> Self {
        Self {
            entries: HashMap::new(),
            budget,
            total: 0,
            clock: 0,
        }
    }

    /// Looks up `key` and marks it as recently used.
    pub fn get(&mut self, key: &K) -> Option<&V> {
        self.clock += 1;
        let clock = self.clock;
        self.entries.get_mut(key).map(|entry| {
            entry.last_used = clock;
            &entry.value
        })
    }

    /// `true` if `key` is cached (does not count as a use).
    #[must_use]
    pub fn contains(&self, key: &K) -> bool {
        self.entries.contains_key(key)
    }

    /// Inserts `value` weighing `bytes`, evicting least-recently-used entries (except
    /// `protected` keys, e.g. the image on screen) until it fits. An item larger than the
    /// whole budget is still stored, so the current image can always be shown.
    pub fn insert(&mut self, key: K, value: V, bytes: u64, protected: &[K]) {
        self.remove(&key);
        while self.total + u128::from(bytes) > u128::from(self.budget) {
            let victim = self
                .entries
                .iter()
                .filter(|(k, _)| !protected.contains(k))
                .min_by_key(|(_, e)| e.last_used)
                .map(|(k, _)| k.clone());
            match victim {
                Some(k) => {
                    self.remove(&k);
                }
                None => break,
            }
        }
        self.clock += 1;
        self.total += u128::from(bytes);
        self.entries.insert(
            key,
            Entry {
                value,
                bytes,
                last_used: self.clock,
            },
        );
    }

    /// Removes and returns `key`.
    pub fn remove(&mut self, key: &K) -> Option<V> {
        self.entries.remove(key).map(|entry| {
            self.total -= u128::from(entry.bytes);
            entry.value
        })
    }

    /// Bytes currently held.
    #[must_use]
    pub fn total_bytes(&self) -> u64 {
        u64::try_from(self.total).unwrap_or(u64::MAX)
    }

    /// Number of entries.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// `true` when empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Changes the budget, evicting as needed.
    pub fn set_budget(&mut self, budget: u64, protected: &[K]) {
        self.budget = budget;
        while self.total > u128::from(self.budget) {
            let victim = self
                .entries
                .iter()
                .filter(|(k, _)| !protected.contains(k))
                .min_by_key(|(_, e)| e.last_used)
                .map(|(k, _)| k.clone());
            let Some(k) = victim else { break };
            self.remove(&k);
        }
    }

    /// Drops everything.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.total = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn evicts_least_recently_used() {
        let mut lru = ByteLru::new(100);
        lru.insert("a", 1, 40, &[]);
        lru.insert("b", 2, 40, &[]);
        assert_eq!(lru.get(&"a"), Some(&1)); // a is now newer than b
        lru.insert("c", 3, 40, &[]);
        assert!(lru.contains(&"a") && lru.contains(&"c") && !lru.contains(&"b"));
        assert_eq!(lru.total_bytes(), 80);
    }

    #[test]
    fn protected_entries_survive() {
        let mut lru = ByteLru::new(100);
        lru.insert("current", 0, 60, &[]);
        lru.insert("next", 1, 60, &["current"]);
        assert!(lru.contains(&"current") && lru.contains(&"next"));
        assert_eq!(lru.total_bytes(), 120); // over budget only because of the protected one
    }

    #[test]
    fn oversized_item_is_still_stored_alone() {
        let mut lru = ByteLru::new(10);
        lru.insert(1, (), 5, &[]);
        lru.insert(2, (), 50, &[]);
        assert_eq!(lru.len(), 1);
        assert!(lru.contains(&2));
    }

    #[test]
    fn replace_and_shrink() {
        let mut lru = ByteLru::new(100);
        lru.insert(1, "x", 30, &[]);
        lru.insert(1, "y", 50, &[]);
        assert_eq!(lru.total_bytes(), 50);
        lru.insert(2, "z", 50, &[]);
        lru.set_budget(60, &[2]);
        assert!(!lru.contains(&1) && lru.contains(&2));
        lru.clear();
        assert!(lru.is_empty() && lru.total_bytes() == 0);
    }

    proptest! {
        #[test]
        fn never_exceeds_budget_without_protection(sizes in prop::collection::vec(1u64..60, 1..100)) {
            let mut lru = ByteLru::new(100);
            for (i, size) in sizes.iter().enumerate() {
                lru.insert(i, (), *size, &[]);
                prop_assert!(lru.total_bytes() <= 100);
                prop_assert!(lru.contains(&i), "newest item always present");
            }
        }

        /// Model-based check: the cache behaves exactly like a simple recency list
        /// (front = least recently used) for any mix of operations, protection sets,
        /// zero-byte and oversize entries and budget changes.
        #[test]
        fn matches_a_reference_model(ops in prop::collection::vec(
            (0u8..4, 0u8..8, prop_oneof![Just(0u64), 1u64..40, Just(500u64), Just(u64::MAX)], prop::collection::vec(0u8..8, 0..3)),
            0..80,
        )) {
            let mut lru = ByteLru::new(100);
            let mut model: Vec<(u8, u64)> = Vec::new();
            let mut budget = 100u64;
            let total = |m: &Vec<(u8, u64)>| m.iter().map(|(_, b)| u128::from(*b)).sum::<u128>();
            for (kind, key, bytes, protected) in ops {
                match kind {
                    0 => {
                        lru.insert(key, bytes, bytes, &protected);
                        model.retain(|(k, _)| *k != key);
                        while total(&model) + u128::from(bytes) > u128::from(budget) {
                            let Some(at) = model.iter().position(|(k, _)| !protected.contains(k)) else { break };
                            model.remove(at);
                        }
                        model.push((key, bytes));
                    }
                    1 => {
                        let hit = lru.get(&key).copied();
                        let at = model.iter().position(|(k, _)| *k == key);
                        prop_assert_eq!(hit, at.and_then(|i| model.get(i)).map(|e| e.1));
                        if let Some(at) = at {
                            let entry = model.remove(at);
                            model.push(entry);
                        }
                    }
                    2 => {
                        let removed = lru.remove(&key);
                        let at = model.iter().position(|(k, _)| *k == key);
                        prop_assert_eq!(removed, at.map(|i| model.remove(i).1));
                    }
                    _ => {
                        budget = u64::from(key) * 30;
                        lru.set_budget(budget, &protected);
                        while total(&model) > u128::from(budget) {
                            let Some(at) = model.iter().position(|(k, _)| !protected.contains(k)) else { break };
                            model.remove(at);
                        }
                    }
                }
                prop_assert_eq!(lru.len(), model.len());
                prop_assert_eq!(lru.total_bytes(), u64::try_from(total(&model)).unwrap_or(u64::MAX));
                for (k, b) in &model {
                    prop_assert!(lru.contains(k), "{} missing", k);
                    prop_assert_eq!(lru.entries.get(k).map(|e| e.bytes), Some(*b));
                }
            }
        }
    }
}
