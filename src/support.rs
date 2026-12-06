//! Leaf support checks.
//!
//! Vanilla leaves carry `distance` (1..=7) and `persistent`. Distance already
//! means "a support block is reachable through leaves within seven steps", so
//! the mod trusts it for ordinary leaves. That is also what keeps a connected
//! neighbouring tree safe: any surviving log within range leaves the distance
//! below 7.
//!
//! Some modded leaves expose `persistent` but not `distance`. For those we run
//! a small local BFS that only walks through leaves and stops at a support
//! block. The search is bounded both in distance and node count.

use std::collections::{HashSet, VecDeque};

use mod_api::*;

/// The tag that makes a block support nearby leaves. It includes `#minecraft:logs`.
pub(crate) const SUPPORT_TAG: &str = "minecraft:prevents_nearby_leaf_decay";
/// The tag that identifies leaves, including leaves from other mods.
pub(crate) const LEAVES_TAG: &str = "minecraft:leaves";
/// Vanilla's maximum leaf distance. A leaf at 7 is already decayable.
pub(crate) const DECAY_DISTANCE: &str = "7";
/// Leaves at vanilla distance 7 are decayable, so the longest supported
/// distance through leaves is 6.
const MAX_SUPPORT_DISTANCE: u8 = 6;
/// Upper bound on the local cube inspected for support sources.
const MAX_SOURCE_SCAN_POSITIONS: usize = 65_536;
/// Upper bound on leaves visited by the scan-wide support BFS.
const MAX_SUPPORT_BFS_NODES: usize = 32_768;
/// Upper bound on leaves visited when re-checking one fallback leaf.
pub(crate) const MAX_DELETE_SUPPORT_NODES: usize = 512;

const DIRECTIONS: [[i32; 3]; 6] = [
    [1, 0, 0],
    [-1, 0, 0],
    [0, 1, 0],
    [0, -1, 0],
    [0, 0, 1],
    [0, 0, -1],
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SupportVerdict {
    Supported,
    Unsupported,
    /// The search hit an unloaded chunk or its node budget; do not decay.
    Unknown,
}

#[derive(Default)]
pub(crate) struct SupportAnalysis {
    supported: HashSet<[i32; 3]>,
    complete: bool,
}

impl SupportAnalysis {
    pub(crate) fn is_complete(&self) -> bool {
        self.complete
    }

    pub(crate) fn contains(&self, pos: [i32; 3]) -> bool {
        self.supported.contains(&pos)
    }
}

pub(crate) fn is_leaf(host: &dyn Host, state: BlockState) -> bool {
    host.block_in_tag(state.block(), LEAVES_TAG) == Some(true)
}

pub(crate) fn is_support(host: &dyn Host, state: BlockState) -> bool {
    host.block_in_tag(state.block(), SUPPORT_TAG) == Some(true)
}

pub(crate) fn is_decayable_distance(distance: Option<&str>) -> bool {
    distance == Some(DECAY_DISTANCE)
}

pub(crate) fn is_persistent_false(persistent: Option<&str>) -> bool {
    persistent == Some("false")
}

/// Marks leaves that still have a support block within vanilla's support
/// distance. The search starts at every support block in a local box and only
/// propagates through leaves; it never deletes anything.
pub(crate) fn analyze(
    host: &mut dyn ServerHost,
    level: LevelRef,
    logs: &[[i32; 3]],
    scan_radius: i32,
) -> SupportAnalysis {
    let mut analysis = SupportAnalysis::default();
    let Some((min, max)) = bounding_box(
        logs,
        scan_radius.saturating_add(MAX_SUPPORT_DISTANCE as i32),
    ) else {
        analysis.complete = true;
        return analysis;
    };
    if cube_volume(min, max) > MAX_SOURCE_SCAN_POSITIONS as u128 {
        // This usually means a very long chain. Vanilla distance remains the
        // authority; the extra protection search is skipped.
        return analysis;
    }

    let mut complete = true;
    let mut sources = Vec::new();
    'scan: for x in min[0]..=max[0] {
        for y in min[1]..=max[1] {
            for z in min[2]..=max[2] {
                let pos = [x, y, z];
                if !level.is_loaded(host, pos) {
                    complete = false;
                    continue;
                }
                let Some(state) = level.block_state(host, pos) else {
                    continue;
                };
                if is_support(host, state) {
                    sources.push(pos);
                    if sources.len() >= MAX_SOURCE_SCAN_POSITIONS {
                        complete = false;
                        break 'scan;
                    }
                }
            }
        }
    }

    let mut visited = HashSet::new();
    let mut queue = VecDeque::new();
    for source in sources {
        for direction in DIRECTIONS {
            let pos = offset(source, direction);
            if !in_box(pos, min, max) {
                continue;
            }
            if !level.is_loaded(host, pos) {
                complete = false;
                continue;
            }
            let Some(state) = level.block_state(host, pos) else {
                continue;
            };
            if is_leaf(host, state) && visited.insert(pos) {
                queue.push_back((pos, 1u8));
            }
        }
    }

    while let Some((pos, depth)) = queue.pop_front() {
        if visited.len() > MAX_SUPPORT_BFS_NODES {
            complete = false;
            break;
        }
        analysis.supported.insert(pos);
        if depth >= MAX_SUPPORT_DISTANCE {
            continue;
        }
        for direction in DIRECTIONS {
            let next = offset(pos, direction);
            if !in_box(next, min, max) {
                continue;
            }
            if !level.is_loaded(host, next) {
                complete = false;
                continue;
            }
            let Some(state) = level.block_state(host, next) else {
                continue;
            };
            if is_leaf(host, state) && visited.insert(next) {
                queue.push_back((next, depth + 1));
            }
        }
    }

    analysis.complete = complete;
    analysis
}

/// Re-checks one leaf without a vanilla `distance`, for the deletion path.
pub(crate) fn has_support(
    host: &mut dyn ServerHost,
    level: LevelRef,
    start: [i32; 3],
    max_nodes: usize,
) -> SupportVerdict {
    if !level.is_loaded(host, start) {
        return SupportVerdict::Unknown;
    }
    let mut visited = HashSet::new();
    visited.insert(start);
    let mut queue = VecDeque::from([(start, 0u8)]);
    while let Some((pos, depth)) = queue.pop_front() {
        if visited.len() > max_nodes {
            return SupportVerdict::Unknown;
        }
        for direction in DIRECTIONS {
            let next = offset(pos, direction);
            if !level.is_loaded(host, next) {
                return SupportVerdict::Unknown;
            }
            let Some(state) = level.block_state(host, next) else {
                return SupportVerdict::Unknown;
            };
            if is_support(host, state) {
                return SupportVerdict::Supported;
            }
            // A leaf at depth d is d + 1 steps from the start. Only expand
            // while the next leaf can still be within distance 6 (supported).
            if depth < MAX_SUPPORT_DISTANCE - 1 && is_leaf(host, state) && visited.insert(next) {
                queue.push_back((next, depth + 1));
            }
        }
    }
    SupportVerdict::Unsupported
}

fn bounding_box(positions: &[[i32; 3]], expand: i32) -> Option<([i32; 3], [i32; 3])> {
    let first = *positions.first()?;
    let mut min = first;
    let mut max = first;
    for pos in positions.iter().skip(1) {
        for axis in 0..3 {
            min[axis] = min[axis].min(pos[axis]);
            max[axis] = max[axis].max(pos[axis]);
        }
    }
    for axis in 0..3 {
        min[axis] = min[axis].saturating_sub(expand);
        max[axis] = max[axis].saturating_add(expand);
    }
    Some((min, max))
}

fn cube_volume(min: [i32; 3], max: [i32; 3]) -> u128 {
    let mut volume = 1u128;
    for axis in 0..3 {
        let length = (max[axis] as i64 - min[axis] as i64 + 1) as u128;
        volume = volume.saturating_mul(length);
    }
    volume
}

fn in_box(pos: [i32; 3], min: [i32; 3], max: [i32; 3]) -> bool {
    (0..3).all(|axis| pos[axis] >= min[axis] && pos[axis] <= max[axis])
}

fn offset(pos: [i32; 3], direction: [i32; 3]) -> [i32; 3] {
    [
        pos[0].saturating_add(direction[0]),
        pos[1].saturating_add(direction[1]),
        pos[2].saturating_add(direction[2]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn support_distance_and_persistence_match_vanilla_text() {
        assert!(is_decayable_distance(Some("7")));
        assert!(!is_decayable_distance(Some("6")));
        assert!(!is_decayable_distance(None));
        assert!(is_persistent_false(Some("false")));
        assert!(!is_persistent_false(Some("true")));
        assert!(!is_persistent_false(None));
    }

    #[test]
    fn cube_volume_handles_a_single_block() {
        assert_eq!(cube_volume([0, 0, 0], [0, 0, 0]), 1);
        assert_eq!(cube_volume([-1, -1, -1], [1, 1, 1]), 27);
    }

    #[test]
    fn bounding_box_expands_and_saturates() {
        let (min, max) = bounding_box(&[[0, 0, 0], [4, -2, 8]], 7).unwrap();
        assert_eq!(min, [-7, -9, -7]);
        assert_eq!(max, [11, 7, 15]);
    }
}
