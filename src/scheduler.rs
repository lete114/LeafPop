//! Per-leaf decay queue with randomized due times.

use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DecayMode {
    /// Vanilla leaf at distance 7: run one vanilla random tick.
    RandomTick,
    /// Modded leaf without `distance`: re-check support, then destroy it.
    DestroyBlock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ScheduledLeaf {
    pub pos: [i32; 3],
    pub due: u64,
    pub mode: DecayMode,
}

/// A scan's leaves, sorted by due tick. A leaf is enqueued at most once.
pub(crate) struct DecayQueue {
    leaves: Vec<ScheduledLeaf>,
    cursor: usize,
    scheduled: HashSet<[i32; 3]>,
}

impl DecayQueue {
    pub(crate) fn new() -> Self {
        Self {
            leaves: Vec::new(),
            cursor: 0,
            scheduled: HashSet::new(),
        }
    }

    pub(crate) fn enqueue(&mut self, leaf: ScheduledLeaf) -> bool {
        if !self.scheduled.insert(leaf.pos) {
            return false;
        }
        self.leaves.push(leaf);
        true
    }

    pub(crate) fn finish(&mut self) {
        self.leaves[self.cursor..].sort_unstable_by_key(|leaf| (leaf.due, leaf.pos));
    }

    pub(crate) fn pop_due(&mut self, now: u64) -> Option<ScheduledLeaf> {
        let leaf = *self.leaves.get(self.cursor)?;
        if leaf.due > now {
            return None;
        }
        self.cursor += 1;
        Some(leaf)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.cursor >= self.leaves.len()
    }

    #[cfg(test)]
    pub(crate) fn remaining(&self) -> usize {
        self.leaves.len().saturating_sub(self.cursor)
    }
}

/// Deterministic per-leaf jitter: the same tick and position give the same
/// delay, while nearby leaves spread over the configured window.
pub(crate) fn random_delay(seed: u64, pos: [i32; 3], min: u64, max: u64) -> u64 {
    let (min, max) = if min <= max { (min, max) } else { (max, min) };
    let span = max - min + 1;
    if span == 1 {
        return min;
    }
    min + splitmix64(seed ^ position_seed(pos)) % span
}

fn position_seed(pos: [i32; 3]) -> u64 {
    (pos[0] as i64 as u64).wrapping_mul(0x9E3779B97F4A7C15)
        ^ (pos[1] as i64 as u64).wrapping_mul(0xC2B2AE3D27D4EB4F)
        ^ (pos[2] as i64 as u64).wrapping_mul(0x165667B19E3779F9)
}

fn splitmix64(mut value: u64) -> u64 {
    value = value.wrapping_add(0x9E3779B97F4A7C15);
    value = (value ^ (value >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94D049BB133111EB);
    value ^ (value >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delay_stays_in_the_requested_window() {
        for x in -4..=4 {
            let delay = random_delay(1234, [x, 0, -x], 20, 100);
            assert!((20..=100).contains(&delay), "delay was {delay}");
        }
        assert_eq!(random_delay(1, [0, 0, 0], 5, 5), 5);
        assert_eq!(
            random_delay(1, [0, 0, 0], 8, 3),
            random_delay(1, [0, 0, 0], 3, 8)
        );
    }

    #[test]
    fn delay_is_stable_for_the_same_inputs() {
        let a = random_delay(42, [3, -7, 11], 20, 100);
        let b = random_delay(42, [3, -7, 11], 20, 100);
        assert_eq!(a, b);
    }

    #[test]
    fn queue_deduplicates_and_sorts_by_due_tick() {
        let mut queue = DecayQueue::new();
        assert!(queue.enqueue(ScheduledLeaf {
            pos: [0, 0, 0],
            due: 30,
            mode: DecayMode::RandomTick,
        }));
        assert!(!queue.enqueue(ScheduledLeaf {
            pos: [0, 0, 0],
            due: 10,
            mode: DecayMode::RandomTick,
        }));
        assert!(queue.enqueue(ScheduledLeaf {
            pos: [1, 0, 0],
            due: 20,
            mode: DecayMode::RandomTick,
        }));
        queue.finish();
        assert_eq!(queue.pop_due(19), None);
        assert_eq!(queue.pop_due(20).unwrap().pos, [1, 0, 0]);
        assert_eq!(queue.pop_due(30).unwrap().pos, [0, 0, 0]);
        assert!(queue.is_empty());
        assert_eq!(queue.remaining(), 0);
    }
}
