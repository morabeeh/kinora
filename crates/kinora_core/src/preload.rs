//! Which neighbours to decode in the background, and in what order (brief §7.5).

use crate::folder::Direction;

/// Job priority. Lower value = more urgent (the worker pool sorts by this).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Priority {
    /// The item on screen.
    Current = 0,
    /// The next item in the direction of travel.
    Ahead = 1,
    /// Further ahead or behind.
    Neighbour = 2,
    /// Filmstrip thumbnails, date-taken reads.
    Background = 3,
}

/// Indexes to load, most urgent first: current, then `ahead` items in the direction of
/// travel, then `behind` items the other way. Wraps around when `wrap` is on.
///
/// ```
/// use kinora_core::{folder::Direction, preload::{plan, Priority}};
/// let jobs = plan(5, 10, Direction::Forward, 2, 1, false);
/// assert_eq!(jobs, vec![(5, Priority::Current), (6, Priority::Ahead), (7, Priority::Neighbour), (4, Priority::Neighbour)]);
/// ```
#[must_use]
pub fn plan(
    current: usize,
    len: usize,
    direction: Direction,
    ahead: usize,
    behind: usize,
    wrap: bool,
) -> Vec<(usize, Priority)> {
    if current >= len {
        return Vec::new();
    }
    let mut jobs = vec![(current, Priority::Current)];
    let step = |distance: usize, forward: bool| -> Option<usize> {
        if forward {
            // `len - current` items remain ahead (current < len), so no addition can
            // overflow even for an absurd `len`.
            let room = len - current;
            if distance < room {
                Some(current + distance)
            } else if wrap {
                Some(distance - room)
            } else {
                None
            }
        } else if let Some(target) = current.checked_sub(distance) {
            Some(target)
        } else if wrap {
            // distance <= len - 1 and current < distance here, so this cannot underflow.
            Some(len - (distance - current))
        } else {
            None
        }
    };
    let forward = direction == Direction::Forward;
    // Further than `len - 1` only revisits items (with wrap) or finds none, so cap the
    // loops: a huge budget must not spin or build a huge list (CORE-11).
    let reach = len.saturating_sub(1);
    let (ahead, behind) = (ahead.min(reach), behind.min(reach));
    for distance in 1..=ahead {
        if let Some(index) = step(distance, forward) {
            let priority = if distance == 1 {
                Priority::Ahead
            } else {
                Priority::Neighbour
            };
            jobs.push((index, priority));
        }
    }
    for distance in 1..=behind {
        if let Some(index) = step(distance, !forward) {
            jobs.push((index, Priority::Neighbour));
        }
    }
    // A set, not `Vec::contains`: with wrap on a short list both directions meet, and a
    // big budget must not make this quadratic.
    let mut seen = std::collections::HashSet::with_capacity(jobs.len());
    jobs.retain(|(index, _)| seen.insert(*index));
    jobs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backward_preloads_the_other_way() {
        let jobs = plan(5, 10, Direction::Backward, 2, 1, false);
        let idx: Vec<_> = jobs.iter().map(|j| j.0).collect();
        assert_eq!(idx, [5, 4, 3, 6]);
    }

    #[test]
    fn edges_without_wrap() {
        let idx: Vec<_> = plan(9, 10, Direction::Forward, 2, 1, false)
            .iter()
            .map(|j| j.0)
            .collect();
        assert_eq!(idx, [9, 8]);
        let idx: Vec<_> = plan(0, 10, Direction::Backward, 2, 1, false)
            .iter()
            .map(|j| j.0)
            .collect();
        assert_eq!(idx, [0, 1]);
    }

    #[test]
    fn edges_with_wrap_and_small_lists() {
        let idx: Vec<_> = plan(9, 10, Direction::Forward, 2, 1, true)
            .iter()
            .map(|j| j.0)
            .collect();
        assert_eq!(idx, [9, 0, 1, 8]);
        let idx: Vec<_> = plan(0, 2, Direction::Forward, 2, 1, true)
            .iter()
            .map(|j| j.0)
            .collect();
        assert_eq!(idx, [0, 1]);
        assert_eq!(plan(3, 3, Direction::Forward, 2, 1, true), vec![]);
        let idx: Vec<_> = plan(0, 1, Direction::Forward, 2, 1, true)
            .iter()
            .map(|j| j.0)
            .collect();
        assert_eq!(idx, [0]);
    }

    #[test]
    fn lite_preloads_one() {
        assert_eq!(
            plan(3, 10, Direction::Forward, 1, 0, false),
            vec![(3, Priority::Current), (4, Priority::Ahead)]
        );
    }

    proptest::proptest! {
        #[test]
        fn plans_are_valid_for_any_list(
            len in proptest::prop_oneof![0usize..4, 0usize..20, proptest::strategy::Just(10_000usize), proptest::strategy::Just(usize::MAX)],
            current_seed in proptest::prelude::any::<usize>(),
            ahead in proptest::prop_oneof![0usize..5, proptest::strategy::Just(usize::MAX)],
            behind in proptest::prop_oneof![0usize..5, proptest::strategy::Just(usize::MAX)],
            forward in proptest::prelude::any::<bool>(),
            wrap in proptest::prelude::any::<bool>(),
        ) {
            let current = if len == 0 { 0 } else { current_seed % len };
            let direction = if forward { Direction::Forward } else { Direction::Backward };
            // Keep the huge cases cheap to check: an `ahead` of usize::MAX on a 10,000
            // list is a 10,000-entry plan (that is the point of the cap).
            let plan = plan(current, len, direction, ahead.min(20_000), behind.min(20_000), wrap);
            if len == 0 {
                proptest::prop_assert!(plan.is_empty());
                return Ok(());
            }
            proptest::prop_assert_eq!(plan.first().copied(), Some((current, Priority::Current)));
            proptest::prop_assert!(plan.iter().all(|(i, _)| *i < len));
            let mut seen: Vec<_> = plan.iter().map(|(i, _)| *i).collect();
            seen.sort_unstable();
            seen.dedup();
            proptest::prop_assert_eq!(seen.len(), plan.len(), "duplicates");
            proptest::prop_assert!(plan.len() <= len);
        }
    }

    #[test]
    fn wrap_backward_matches_modular_arithmetic() {
        for len in 1..12usize {
            for current in 0..len {
                let jobs = plan(current, len, Direction::Backward, len, 0, true);
                for (distance, (index, _)) in jobs.iter().enumerate() {
                    assert_eq!(*index, (current + len * 2 - distance) % len);
                }
            }
        }
    }

    #[test]
    fn huge_budgets_do_not_spin() {
        let jobs = plan(0, 3, Direction::Forward, usize::MAX, usize::MAX, true);
        assert_eq!(jobs.len(), 3);
        let jobs = plan(usize::MAX - 1, usize::MAX, Direction::Backward, 2, 2, true);
        assert_eq!(jobs.len(), 5);
    }
}
