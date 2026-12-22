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
            let target = current.checked_add(distance)?;
            if target < len {
                Some(target)
            } else if wrap {
                Some(target % len)
            } else {
                None
            }
        } else if let Some(target) = current.checked_sub(distance) {
            Some(target)
        } else if wrap {
            Some((current + len - distance % len) % len)
        } else {
            None
        }
    };
    let forward = direction == Direction::Forward;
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
    let mut seen = Vec::with_capacity(jobs.len());
    jobs.retain(|(index, _)| {
        let fresh = !seen.contains(index);
        seen.push(*index);
        fresh
    });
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
}
